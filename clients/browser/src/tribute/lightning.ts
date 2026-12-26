import { LightningAudio, type Cue } from './lightning-audio';
import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldFrame } from '../original-world-data';
import type { BiomeId } from './atmosphere';
import type { Fracture } from './fracture';
import type { TributeVfx } from './vfx';
import { isSpellEmitter, WATER_HEIGHT } from './world-lighting';
import { masonry } from './building-materials';

type RGB = readonly [number, number, number];
type Mark = (x:number,y:number,z:number,r:number,color:RGB,alpha:number,shape?:number,u?:number,h?:number,w?:number)=>void;
type Light = (x:number,y:number,z:number,color:RGB,power:number,radius:number)=>void;
type Point = { x:number; y:number; z:number };
type Sample=Point & {owner:number; id:number; phase:number; family:number; since:number;dx:number;dy:number;dz:number};
type Cloud=Point & {owner:number;born:number};
type Birth=Cloud & {last:number;tick:bigint;tip:Point};
type Flash = { a:Point; b:Point; born:number; seed:number; storm:boolean; owner:number };
type Contact=Point & { kind:'sea'|'lava'|'stone'|'sand'|'grass'|'wall'|'wood'|'ceiling';seed:number;start:number;stage:number };
const blue: RGB=[.18,.46,1.31], white: RGB=[1.37,1.8,2.27], lilac: RGB=[.57,.33,1.28];
const salt: RGB=[.18,1.32,1.58], gold: RGB=[2.8,1.08,.26];
const tau=Math.PI*2;
const cell=(x:number,z:number)=>((Math.floor(z/4)&255)<<8)|(Math.floor(x/4)&255);
const rand=(n:number)=>((Math.imul(n^(n>>>16),0x45d9f3b)>>>0)%65521)/65521;
const distance=(p:Point,q:Point)=>Math.hypot(wrappedDelta(p.x,q.x),p.y-q.y,wrappedDelta(p.z,q.z));
const local=(p:Point,eye:Point)=>({x:eye.x+wrappedDelta(p.x,eye.x),y:p.y,z:eye.z+wrappedDelta(p.z,eye.z)});

/** The simulation alone selects launch paths, storm children and damage.
 * Keep a short optical history so an instantaneous ray survives a slow frame. */
export class Lightning {
  contact?:(x:number,y:number,z:number)=>void;
  readonly cloudLight=new THREE.Vector4(0,0,0,0);
  private readonly flashes:Flash[]=[];
  private readonly right=new THREE.Vector3();
  private readonly up=new THREE.Vector3();
  private readonly axis=new THREE.Vector3();
  private readonly side=new THREE.Vector3();
  private readonly lift=new THREE.Vector3();
  private time=0;
  private budget=0;
  private p!:TerrainPlanes;
  private eye!:THREE.Vector3;

  private readonly vfx:TributeVfx;
  private readonly biome:BiomeId;
  private readonly mark:Mark;
  private readonly light:Light;
  private readonly debris?:Fracture;
  private readonly shield?:(owner:number,from:Point,to:Point)=>boolean;
  readonly audio=new LightningAudio();

  constructor(vfx:TributeVfx,biome:BiomeId,mark:Mark,light:Light,debris?:Fracture,shield?:Lightning["shield"]){
    this.vfx=vfx;this.biome=biome;this.mark=mark;this.light=light;this.debris=debris;this.shield=shield;
  }

  private sound(p:Point,kind:Cue,storm:boolean){
    const d=distance(p,this.eye);
    if(d>125)return;
    const pan=(wrappedDelta(p.x,this.eye.x)*this.right.x+wrappedDelta(p.z,this.eye.z)*this.right.z)/Math.max(1,d);
    this.audio.play(kind,pan,(storm&&kind!=='thunder'?.53:1)/(1+d*.025),this.biome==='cave');
  }

  private wire(a:Point,b:Point,width:number,hue:RGB,energy:number){
    if(energy<.009 || this.budget<=0)return;
    this.budget--;
    this.mark(a.x,a.y,a.z,width,hue,energy,9,b.x,b.y,b.z);
  }

  // A stepped leader leaves an ionised path. Re-strikes reuse its broad
  // bends. The last subdivisions and dying tips have shorter memories.
  private readonly leader=Array.from({length:65},()=>new THREE.Vector3());
  private channel(a:Point,b:Point,seed:number,age:number,energy:number,branch=true,stroke=-1,phase=0) {
    const axis=this.axis.set(b.x-a.x,b.y-a.y,b.z-a.z);
    const len=axis.length();
    if(len<.09||len>105||energy<.012||this.budget<6)return;
    axis.multiplyScalar(1/len);
    const side=this.side.set(Math.abs(axis.y)>.91?1:0,Math.abs(axis.y)>.91?0:1,0).cross(axis).normalize();
    const lift=this.lift.crossVectors(axis,side);
    const steps=len<7?8:len<16?16:len<39?32:64;
    const path=this.leader, flutter=stroke<0?Math.floor(age*49):stroke;
    path[0]!.set(a.x,a.y,a.z);path[steps]!.set(b.x,b.y,b.z);
    const salt=Math.imul(seed+1,0x27d4eb2d);
    let width=Math.min(.48,.22+.0058*len);
    if(!branch)width*=.76;
    for(let span=steps;span>1;span>>=1){
      const amp=Math.min(3.7,len*.11)*Math.pow(span/steps,.73);
      for(let j=span>>1;j<steps;j+=span){
        const n=salt^Math.imul(j,0x6c8e9cf5);
        const jitter=span<=4?.39:0;
        const dx=rand(n)-.5+jitter*(rand(n+flutter*301)-.5);
        const dy=rand(n+7373)-.5+jitter*(rand(n+flutter*217)-.5);
        path[j]!.lerpVectors(path[j-span/2]!,path[j+span/2]!,.39+.22*rand(n-7541))
          .addScaledVector(side,2*amp*dx).addScaledVector(lift,2*amp*dy);
      }
    }
    // Reserve the channel first, even during paired storms.
    for(let j=1;j<=steps;j++){
      const w=width*(1.07-.26*j/steps)*(.87+.24*rand(salt+j*6121));
      // The dart retraces the established path from the terminal.
      // The outgoing leader remains visible even on a single-frame hit.
      const dt=phase-.026*(1-j/steps);
      const back=stroke<0?0:dt<0?0:Math.exp(-dt*69);
      const hue=stroke>=0&&phase>.053?lilac:blue;
      this.wire(path[j-1]!,path[j]!,w*(.78+.31*back),hue,energy*(.78+.69*back));
      if(stroke>=0 && phase>.021 && this.budget>steps-j+18 && energy>.039){
        const u=path[j-1]!,v=path[j]!;
        this.mark(u.x,u.y,u.z,w*1.53,lilac,.26*energy,1,v.x,v.y,v.z);
        this.budget--;
      }
    }
    if(!branch || energy<.068)return;
    let forks=0;
    for(let j=2;j<steps-1&&forks<7&&this.budget>12;j++){
      const n=salt^Math.imul(j,0x51db3437);
      const q=path[j]!,p=path[j-1]!,v=path[j+1]!;
      const bend=Math.min(1,Math.hypot(v.x+p.x-2*q.x,v.y+p.y-2*q.y,v.z+p.z-2*q.z)*steps/len);
      if(rand(n)>(.038+.21*bend)*Math.min(1,30/steps))continue;
      forks++;
      const length=Math.min(14,len*(.076+.29*rand(n+531)**2))*(1-.48*j/steps);
      const phi=tau*rand(n+47),angle=.38+rand(n+8921)*.81;
      const count=Math.max(4,Math.min(17,Math.ceil(length*1.86)));
      let start:Point=q,tip=phi;
      // Only some branches retain enough charge for the next stroke.
      const pulse=(.27+.68*rand(n+Math.floor(age*33)*3797))*
        (stroke>0&&rand(n+stroke*7127)<.42?.13:1);
      const power=energy*pulse*(.69+.28*rand(n+617));
      for(let i=1;i<=count;i++){
        const k=n+i*32771,t=i/count;
        tip+=1.31*(rand(k)-.5);
        const delta=angle+1.25*(rand(k-47)-.5);
        const step=length*(.6+.83*rand(k+881))/count;
        const u=Math.cos(tip)*Math.sin(delta)*step,w=Math.sin(tip)*Math.sin(delta)*step,d=Math.cos(delta)*step;
        const end={x:start.x+side.x*u+lift.x*w+axis.x*d,
          y:start.y+side.y*u+lift.y*w+axis.y*d,z:start.z+side.z*u+lift.z*w+axis.z*d};
        if(end.y<terrainHeight(this.p,end.x,end.z))break;
        this.wire(start,end,width*(.54-.4*t),lilac,power*(1-.86*t));
        if(i>1&&t<.7&&rand(k+77)<.18){
          let bud=end;
          for(let l=0;l<4;l++){
            const split=.38+rand(k+811*l);
            const next={x:bud.x+.66*(d*axis.x+split*(w*side.x-u*lift.x)),
              y:bud.y+.66*(d*axis.y+split*(w*side.y-u*lift.y)),
              z:bud.z+.66*(d*axis.z+split*(w*side.z-u*lift.z))};
            if(next.y<terrainHeight(this.p,next.x,next.z))break;
            this.wire(bud,next,width*(.23-.043*l),blue,power*(.42-.1*l));bud=next;
          }
        }
        start=end;
      }
    }
  }

  // Two independent channels fit a paired storm without stealing the
  // radial lens from a concurrent Meteor. Positions are in view space.
  readonly optics=Array.from({length:4},()=>new THREE.Vector4());
  private readonly viewPoint=new THREE.Vector3();
  private readonly priorities=[0,0];
  private opticalPath(a:Point,b:Point,power:number,age:number,camera:THREE.Camera){
    const score=power*Math.min(42,distance(a,b));
    const index=this.priorities[0]!<=this.priorities[1]!?0:1;
    if(score<=this.priorities[index]!)return;
    this.priorities[index]=score;
    const p=this.viewPoint.set(a.x,a.y,a.z).applyMatrix4(camera.matrixWorldInverse);
    this.optics[2*index]!.set(p.x,p.y,p.z,power);
    p.set(b.x,b.y,b.z).applyMatrix4(camera.matrixWorldInverse);
    this.optics[2*index+1]!.set(p.x,p.y,p.z,age);
  }

  private readonly hits:Contact[]=[];
  private strike(q:Point,seed:number,storm:boolean){
    const {x,z}=q, cave=this.biome==='cave',wet=this.vfx.liquidAt(this.p,x,z);
    const floor=wet?WATER_HEIGHT:terrainHeight(this.p,x,z);
    const roof=cave?terrainHeight({...this.p,heights:this.p.secondary},x,z):Infinity;
    const ceiling=Math.abs(q.y-roof)<2.4 && roof-floor>3;
    const tile=this.p.types[cell(x,z)]!;
    if(!ceiling && (q.y-floor>(masonry(tile)?3.6:1.48) || q.y<floor-6))return;
    const kind:Contact['kind']=ceiling?'ceiling':wet?(cave?'lava':'sea'):
      tile===26?'wood':masonry(tile)?'wall':!cave&&(tile===4||tile===5)?'sand':
      !cave&&tile===3?'grass':'stone';
    const y=ceiling?roof-.3:floor+.12;
    if(this.hits.some(h=>this.time-h.start<.17 && distance(h,{x,y,z})<3.5))return;
    if(this.hits.length>=14)this.hits.shift();
    this.hits.push({x,y,z,start:this.time,kind,stage:0,seed});
    this.contact?.(x,y,z);
    if(kind==='sea'){
      const water=(u:number,w:number)=>this.vfx.liquidAt(this.p,u,w);
      this.vfx.sea.current.strike(x,z,seed,(u,w)=>water(u,w)&&terrainHeight(this.p,u,w)<WATER_HEIGHT);
      this.vfx.sea.strike(x,z,0,water,.49);
    }else if(kind==='lava')this.vfx.vent(x,y,z,1.4);
    else {
      const count=ceiling?6:kind==='wall'||kind==='wood'?4:3;
      const material=kind==='ceiling'?'basalt':kind==='wall'?'plaster':kind==='grass'?'leaf':kind;
      this.vfx.debrisContact(this.p,x,y,z,kind==='sand'?1.12:.53,false);
      for(let j=0;j<count;j++){
        const a=seed+j*2.4;
        this.debris?.throw(x,y,z,material,kind==='wood'?.71:kind==='sand'?.12:.31,rand(seed+j),
          Math.cos(a)*3,ceiling?-3-j:2+j,Math.sin(a)*3,1.8);
      }
      if(kind==='wood')this.vfx.vent(x,y,z,.6);
    }
    this.sound(q,kind==='sea'?'hiss':'contact',storm);
  }

  private surface(h:Contact){
    const {x,y,z}=local(h,this.eye), age=this.time-h.start;
    const sea=h.kind==='sea',hot=h.kind==='lava'||h.kind==='wood'||h.kind==='sand';
    if(sea && age>.068 && h.stage===0){
      this.vfx.lightningSpray(x,z);
      h.stage=1;
    }
    if(sea && h.stage<4 && age>.115+.151*(h.stage-1)){
      this.vfx.vent(x,y,z,1.24+.3*h.stage,true);
      h.stage++;
    }
    // Delayed return across the still-wet sheet. The current solver
    // clips the secondary branches at shorelines and steep dry banks.
    if(sea && h.stage===4 && age>.57){
      const wet=(u:number,w:number)=>this.vfx.liquidAt(this.p,u,w)&&terrainHeight(this.p,u,w)<WATER_HEIGHT;
      if(wet(x,z))this.vfx.sea.current.strike(x,z,h.seed+831,wet);
      h.stage++;
    }
    const power=Math.exp(-age*5.3);
    this.mark(x,y,z,sea?5.6:3.45,sea?salt:hot?gold:white,power);
    if(age>.66)return;
    const sign=h.kind==='ceiling'?-1:1;
    const ink=sea?salt:hot?gold:h.kind==='grass'?[1.74,1.46,.5] as const:white;
    // Short ballistic streamers cross the spray and curl over under gravity.
    for(let k=0;k<(sea?17:9);k++){
      const a=k*2.4+h.seed,t=age, speed=3+rand(h.seed*321+k)*6;
      const r=t*speed, lift=sign*(4+rand(k*129+h.seed)*9);
      const u=x+r*Math.cos(a),w=z+r*Math.sin(a),v=y+t*(lift-16*t);
      if(v<y && sign===1 || sea&&!this.vfx.liquidAt(this.p,u,w))continue;
      this.mark(u,v,w,.067,ink,1-age/.66,1,u-.035*speed*Math.cos(a),v-.035*(lift-32*t),w-.035*speed*Math.sin(a));
    }
    if(sea||sign<0||age>.41)return;
    // Crawl along published surface relief. Stop before bridging a
    // doorway, the far bank of a channel, or a drop-off.
    for(let j=0;j<5;j++){
      let p={x,y,z};
      for(let i=0;i<6 && i<age*88;i++){
        const a=h.seed+j*tau/5+.53*Math.sin(j*43+i*7);
        const u=p.x+.68*Math.cos(a),w=p.z+.68*Math.sin(a);
        const height=terrainHeight(this.p,u,w)+.14;
        if(Math.abs(height-p.y)>2.2||this.vfx.liquidAt(this.p,u,w)!==(h.kind==='lava'))break;
        const next={x:u,y:height,z:w};
        this.wire(p,next,.16,ink,power*(1-i/7));
        p=next;
      }
    }
  }

  private illuminate(a:Point,b:Point,power:number,twin:boolean){
    // The existing lights illuminate the terrain, facades, foliage,
    // animated sprites and cave walls as well as the sea reflection.
    const amount=this.biome==='day'?1.45:1;
    this.light(b.x,b.y+.85,b.z,[.36,.66,1.33],power*2.08*amount,32);
    if(twin)return;
    this.light(a.x*.28+b.x*.72,a.y*.28+b.y*.72+1,a.z*.28+b.z*.72,blue,power*.86*amount,24);
    if(distance(a,b)>21)
      this.light(a.x*.65+b.x*.35,a.y*.65+b.y*.35,a.z*.65+b.z*.35,lilac,power*.33,17);
  }

  private discharge(f:Flash,camera:THREE.Camera,primary:boolean,twin:boolean){
    const t=this.time-f.born;
    const a=local(f.a,this.eye),b=local(f.b,this.eye);
    const second=.066+.062*rand(f.seed*7823);
    const third=second+.049+.089*rand(f.seed*5387);
    const pulse=(delay:number)=>t<delay?0:Math.exp(-32*(t-delay));
    const energy=.13*Math.exp(-t*6.9)+.91*pulse(0)+.76*pulse(second)+
      (.23+.49*rand(f.seed*2839))*pulse(third);
    if(distance(b,this.eye)>185)return;
    const power=energy*(f.storm?.85:1);
    const stroke=t>=third?2:t>=second?1:0;
    const phase=t-(stroke===2?third:stroke===1?second:0);
    this.channel(a,b,f.seed,t,power,primary||t<.065,stroke,phase);
    if(this.biome!=='cave' && power>this.cloudLight.w){
      const dx=b.x-this.eye.x,dz=b.z-this.eye.z;
      const dy=Math.max(8,b.y-this.eye.y+15);
      const len=Math.hypot(dx,dy,dz);
      this.cloudLight.set(dx/len,dy/len,dz/len,power);
    }
    this.mark(b.x,b.y,b.z,f.storm?1.95:2.93,white,power*.8);
    if(primary){
      this.opticalPath(a,b,power,t,camera);
      this.illuminate(a,b,power,twin);
    }
  }

  // Native lightning publishes a chain of white star sprites along
  // the ray. Keep its animated selectors in the normal draw gate, but
  // show a single channel. Never suppress another spell's splash.
  private readonly replaced=new Set<number>();
  private readonly owners=new Set<number>();
  private readonly splashes=new Map<number,number>();
  private readonly stormIds=new Set<number>();
  private prepared?:bigint;

  // Presentation can skip several simulation ticks, including the
  // entire approach to the sea. Match the published impact position
  // first, then allow for the measured six units of travel per tick.
  private landed(b:Point,owner:number,tick:bigint,r:readonly number[]){
    for(let j=0;j<r.length;j+=8){
      if(r[j+1]!==owner || r[j+2]!==7 || r[j+3]!==1)continue;
      const p={x:r[j+4]!/64,y:((r[j+6]!<<16)>>16)/64,z:r[j+5]!/64};
      if(distance(p,b)<1.5)return true;
    }
    for(const f of this.flyers.values()){
      const gap=Number(tick-f.tick);
      if(owner!==f.owner || gap<1 || gap>4 || b.y>f.tip.y+1.5)continue;
      if(distance(f.tip,b)<=1.5+6.5*gap)return true;
    }
    return false;
  }

  replacements(frame:WorldFrame){
    if(this.prepared===frame.tick)return this.replaced;
    this.prepared=frame.tick;
    this.owners.clear();this.replaced.clear();this.stormIds.clear();
    const r=frame.spellVisuals??[];
    for(let j=0;j<r.length;j+=8)if(r[j+2]===7)this.owners.add(r[j+1]!);
    for(const f of this.flashes)this.owners.add(f.owner);
    for(const f of this.flyers.values())this.owners.add(f.owner);
    if(!this.owners.size && !this.splashes.size)return this.replaced;
    for(const [id,owner] of this.splashes){
      if(!frame.sprites.some(s=>s.entity===id && s.source===owner && s.renderParameter===244 && s.baseTmap===186))
        this.splashes.delete(id);
    }
    for(const s of frame.sprites){
      if(s.renderParameter===272 && s.baseTmap===202)this.stormIds.add(s.entity);
      if(s.renderParameter===216 && s.baseTmap===151 && this.owners.has(s.source))this.replaced.add(s.entity);
      if(s.renderParameter!==244 || s.baseTmap!==186)continue;
      if(!this.splashes.has(s.entity) && !this.lastSplash.has(s.entity)){
        const b={x:s.x/64,y:s.z/64,z:s.y/64};
        if(Math.abs(b.y)>2.7)continue;
        if(this.landed(b,s.source,frame.tick,r))this.splashes.set(s.entity,s.source);
      }
      if(this.splashes.has(s.entity))this.replaced.add(s.entity);
    }
    return this.replaced;
  }

  private readonly clouds=new Map<number,Cloud>();
  private readonly flyers=new Map<number,Birth>();
  private readonly terminals=new Set<number>();
  private readonly lastSplash=new Set<number>();
  private tick?:bigint;
  private readonly events=new Set<number>();

  private origin(frame:WorldFrame,owner:number,source:Point){
    if(owner===frame.spellViewer)return source;
    const s=frame.sprites.find(v=>v.entity===owner && v.drawOrder!==0xffffffff);
    if(s)return {x:s.x/64,y:s.z/64+s.height/128,z:s.y/64};
  }

  private start(frame:WorldFrame,b:Point,seed:number,owner:number,source:Point,water=false){
    let root:Cloud|undefined,closest=48;
    for(const cloud of this.clouds.values()){
      const d=distance(cloud,b);
      if(cloud.owner===owner && d<closest && this.time-cloud.born>.085){
        root=cloud;closest=d;
      }
    }
    let origin:Point|undefined=root??this.origin(frame,owner,source);
    const storm=!!root;
    // A ray and its endpoint can be published together or one tick apart.
    // Use the measured muzzle position for the direct ray when available.
    if(!storm && origin){
      let best=7;
      for(const f of this.flyers.values()){
        if(f.owner!==owner)continue;
        const d=distance(origin,f);
        if(d<best){best=d;origin=f;}
      }
    }
    const hit=!water && ((origin && this.shield?.(owner,origin,b)) || this.actor(frame,b,owner));
    if(!hit)this.strike(b,seed,storm);
    if(!origin)return;
    if(this.flashes.some(f=>f.owner===owner && this.time-f.born<.085 && distance(f.b,b)<2.7))return;
    if(!storm && owner===frame.spellViewer){
      const along=this.axis.set(wrappedDelta(b.x,source.x),b.y-source.y,wrappedDelta(b.z,source.z));
      const right=this.right,sign=along.dot(right)>0?1:-1;
      if(distance(source,origin)<1.35){
        origin={x:source.x+right.x*sign*2.65,y:source.y-1.32,z:source.z+right.z*sign*2.65};
      }
    }
    if(distance(origin,b)>105 || distance(b,this.eye)>195)return;
    if(this.flashes.length>=20)this.flashes.shift();
    this.flashes.push({a:{x:origin.x,y:origin.y,z:origin.z},b,born:this.time,owner,storm,seed});
    if(!storm)this.sound(b,'crack',false);
  }

  private observe(frame:WorldFrame,rows:ReadonlyMap<number,Sample>,source:Point){
    const time=this.time;
    this.replacements(frame);
    for(const [id,c] of this.clouds){
      const s=rows.get(id);
      if(!s||s.phase!==2||s.family!==7||s.owner!==c.owner)this.clouds.delete(id);
    }
    for(const id of this.terminals){
      const s=rows.get(id);
      if(!s||s.phase!==2||s.family!==7)this.terminals.delete(id);
    }
    for(const [id,s] of this.flyers){
      const row=rows.get(id);
      if(!row||row.phase!==1||row.family!==7||row.owner!==s.owner){
        if(time-s.last>.135)this.flyers.delete(id);
      }
    }
    for(const c of rows.values()){
      if(c.family!==7)continue;
      const {x,y,z,owner,id}=c;
      if(c.phase===1){
        const old=this.flyers.get(id);
        if(!old||old.owner!==owner||old.born!==c.since)
          this.flyers.set(id,{owner,x,y,z,born:c.since,last:time,tick:frame.tick,tip:{x,y,z}});
        else {old.last=time;old.tick=frame.tick;old.tip={x,y,z};}
      }
      // Both native impact types use family 7. Only the rising storm
      // controller has the storm particle. No extra gameplay metadata.
      if(c.phase!==2)continue;
      const old=this.clouds.get(id);
      if(old){old.x=x;old.y=y;old.z=z;continue;}
      if(!this.stormIds.has(id))continue;
      this.clouds.set(id,{owner,x,y,z,born:time});
      this.sound(c,'thunder',true);
    }
    for(const c of rows.values()){
      if(c.family===7 && c.phase===2 && !this.clouds.has(c.id) && !this.terminals.has(c.id)){
        this.terminals.add(c.id);
        this.start(frame,{x:c.x,y:c.y,z:c.z},c.id,c.owner,source);
      }
    }
    // On water the storm projectile retires into a splash instead of
    // creating a storm. Match both owner and path before showing a strike.
    this.events.clear();
    for(const s of frame.sprites){
      if(s.renderParameter!==244 || s.baseTmap!==186)continue;
      this.events.add(s.entity);
      if(this.lastSplash.has(s.entity))continue;
      const b={x:s.x/64,y:s.z/64,z:s.y/64};
      if(Math.abs(b.y)>2.7||!this.vfx.liquidAt(this.p,b.x,b.z))continue;
      if(this.splashes.get(s.entity)===s.source)this.start(frame,b,s.entity,s.source,source,true);
    }
    this.lastSplash.clear();
    for(const id of this.events)this.lastSplash.add(id);
  }

  private storm(c:Cloud,id:number,paired:boolean){
    const p=local(c,this.eye),age=this.time-c.born;
    if(distance(this.eye,p)>175)return;
    const glow=.67+.17*Math.sin(21*age+id)+.13*Math.cos(39*age);
    const hue=paired?lilac:blue;
    this.mark(p.x,p.y,p.z,6.7,hue,.69*glow);
    this.mark(p.x,p.y,p.z,1.56,white,glow);
    this.light(p.x,p.y+1,p.z,hue,glow*1.55,24);
    for(let j=0;j<5;j++){
      const a=id+j*2.4+age*2.2;
      const r=(paired?3.68:3.08)*(.67+.29*Math.cos(a+age*8));
      const u=p.x+Math.sin(a)*r,w=p.z+Math.cos(a)*r;
      const h=Math.max(terrainHeight(this.p,u,w)+.26,p.y+.96*Math.cos(a*3)-.41);
      const cloud={x:u,y:h,z:w};
      this.mark(u,h,w,r+1.2,[.15,.21,.52],.3,4,a*.18,age*.55,-1);
      this.channel(p,cloud,j+id,age,.33*glow,false);
    }
  }

  private readonly coronas:{id:number;born:number;balloon:boolean}[]=[];
  private actor(frame:WorldFrame,b:Point,owner:number){
    let best=1.85,chosen=0,balloon=false;
    for(const s of frame.sprites){
      if(s.entity===owner||s.entity<=0||s.entity>=1000||s.drawOrder===0xffffffff||
        s.height<46||s.pixelMode===8||isSpellEmitter(s)||s.renderParameter===216||s.renderParameter===272||
        s.renderParameter===244||s.renderParameter===7 || s.source===owner)continue;
      const dx=wrappedDelta(s.x/64,b.x),dz=wrappedDelta(s.y/64,b.z);
      const h=b.y-s.z/64;
      const dist=dx*dx+dz*dz+Math.max(0,-h,h-s.height/64)**2;
      if(dist<best){
        best=dist;chosen=s.entity;balloon=s.selector>=88&&s.selector<=95;
      }
    }
    if(!chosen)return false;
    if(this.coronas.length<8 && !this.coronas.some(c=>c.id===chosen))
      this.coronas.push({id:chosen,born:this.time,balloon});
    return true;
  }

  private wrap(frame:WorldFrame){
    for(let j=this.coronas.length-1;j>=0;j--){
      const c=this.coronas[j]!,t=this.time-c.born;
      const s=frame.sprites.find(r=>r.entity===c.id && r.drawOrder!==0xffffffff && r.pixelMode!==8);
      if(!s || t>=.38){this.coronas.splice(j,1);continue;}
      const p=local({x:s.x/64,y:s.z/64,z:s.y/64},this.eye);
      const height=Math.min(9,s.height/64),r=height*(c.balloon?.34:.25);
      if(c.balloon)this.light(p.x,p.y+height*.65,p.z,white,.69*Math.exp(-t*9),8);
      const power=Math.exp(-t*7);
      for(let k=0;k<2;k++){
        let prev:Point|undefined;
        for(let i=0;i<=14;i++){
          const u=i/14,a=k*Math.PI+u*6+t*9+.41*Math.sin(i*15);
          const across=r*Math.cos(a)*Math.sin(Math.PI*u);
          const q={x:p.x+this.right.x*across+r*Math.sin(a)*this.right.z,
            y:p.y+u*height,z:p.z+this.right.z*across-r*Math.sin(a)*this.right.x};
          if(prev)this.wire(prev,q,.175,blue,power);
          if(i%5===1)this.mark(q.x,q.y,q.z,.12,white,power,1,q.x+across*t*5,q.y+t*2,q.z+across*t*3);
          prev=q;
        }
      }
    }
  }

  // Place the short ignition just inside the actual casting edge. Do
  // not attach a hand effect to a remote player or a spectator camera.
  private ignition(c:Sample,source:Point,camera:THREE.Camera){
    const age=this.time-c.since;
    if(age>.21 || distance(source,this.eye)>1.5)return;
    let side=-1;
    for(const f of this.flyers.values()){
      if(f.owner!==c.owner || distance(f,source)>7)continue;
      side=wrappedDelta(f.x,source.x)*this.right.x+wrappedDelta(f.z,source.z)*this.right.z>0?1:-1;
      break;
    }
    const power=(1-age/.21)**2;
    const origin=this.up.set(side*.83,-.74,.88).unproject(camera);
    const r=origin.distanceTo(this.eye);
    this.mark(origin.x,origin.y,origin.z,.25*r,blue,power*.64);
    for(let k=0;k<5;k++){
      const a=k*2.4+age*14;
      const end=new THREE.Vector3(side*(.91+.1*Math.sin(a)),-.65+.27*Math.cos(a),.88).unproject(camera);
      const prev=origin.clone().lerp(end,.57);
      prev.y+=r*.042*Math.sin(a*5);
      this.wire(origin,prev,r*.013,lilac,power*.64);
      this.wire(prev,end,r*.007,blue,power*.43);
    }
  }

  reset(){
    this.tick=this.prepared=undefined;
    this.splashes.clear();this.replaced.clear();this.stormIds.clear();this.owners.clear();
    this.flashes.length=this.hits.length=this.coronas.length=0;
    this.flyers.clear();this.clouds.clear();this.terminals.clear();this.lastSplash.clear();
    this.cloudLight.w=0;
    this.optics[0]!.w=this.optics[2]!.w=0;
    this.audio.stop();
  }

  update(frame:WorldFrame,p:TerrainPlanes,camera:THREE.PerspectiveCamera,time:number,
    rows:ReadonlyMap<number,Sample>,pose?:Point){
    this.time=time;this.p=p;this.eye=camera.position;
    this.cloudLight.w=0;
    this.optics[0]!.w=this.optics[2]!.w=0;
    this.priorities.fill(0);
    this.budget=920;
    this.right.setFromMatrixColumn(camera.matrixWorld,0);
    const source=pose??this.eye;
    if(this.tick!==frame.tick){
      this.tick=frame.tick;
      let active=this.flyers.size || this.clouds.size || this.terminals.size;
      if(!active)for(const c of rows.values())if(c.family===7){active=1;break;}
      if(active)
        this.observe(frame,rows,source);
      else this.lastSplash.clear();
    }
    const paired=this.clouds.size>1;
    for(const [id,cloud] of this.clouds)this.storm(cloud,id,paired);
    let main=0;
    for(let i=this.flashes.length-1;i>=0;i--){
      const f=this.flashes[i]!;
      if(time-f.born>.39){this.flashes.splice(i,1);continue;}
      this.discharge(f,camera,main++<(paired?2:1),paired);
    }
    for(const c of rows.values()){
      if(c.family!==7)continue;
      if(c.phase===3 && c.owner===frame.spellViewer)this.ignition(c,source,camera);
      if(c.phase!==1)continue;
      const b=local(c,this.eye);
      if(distance(b,this.eye)>160)continue;
      const a={x:b.x-c.dx,y:b.y-c.dy,z:b.z-c.dz};
      if(distance(a,b)<14)this.channel(a,b,c.id,time-c.since,.67,false);
      this.mark(b.x,b.y,b.z,1.51,blue,.72);
      if(!main && !this.clouds.size)this.light(b.x,b.y,b.z,blue,.63,14);
    }
    for(let j=this.hits.length-1;j>=0;j--){
      const h=this.hits[j]!;
      if(time-h.start>.92)this.hits.splice(j,1);
      else this.surface(h);
    }
    this.wrap(frame);
  }
}
