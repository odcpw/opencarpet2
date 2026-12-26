import { terrainHeight, wrappedDelta, type TerrainPlanes } from '../original-world-data';
import type { Vector3 } from 'three';
import type { Fracture } from './fracture';
import type { TributeVfx } from './vfx';
import type { WindField } from './wind';
import type { BiomeId } from './atmosphere';
import { masonry } from './building-materials';

type Color=readonly [number,number,number];
type Mark=(x:number,y:number,z:number,size:number,rgb:Color,opacity:number,kind?:number,
           tx?:number,ty?:number,tz?:number)=>void;
type Lamp=(x:number,y:number,z:number,rgb:Color,power:number,radius:number)=>void;
const heat:Color=[3.52,.52,.034], smoke:Color=[.23,.17,.14];
const TAU=Math.PI*2;
type Vent={id:number,x:number,z:number,start:number,last:number,puff:number,spray:number,
  flows?:{reach:number,velocity:number,volume:number,temperature:number}[],
  bombs?:{t:number,y:number,dx:number,dz:number,vy:number,size:number}[]};
type Foundation={
  x:number,z:number,r:number,start:number,last:number,emit:number,
  base:number,rise:number,wet:boolean,shore:number,drain:number
};
const loam:Color=[.34,.19,.098], shale:Color=[.085,.055,.038], spume:Color=[.92,1.26,1.41];
const tile=(x:number,z:number)=>(Math.floor(x/4)&255)|((Math.floor(z/4)&255)<<8);
const hash=(i:number)=>(Math.imul(i^(i>>>12),0x9e3779b1)>>>0)/4294967296;

/** Local presentation of the last few terrain edits. All coordinates are
 * renderer units. Height, wetness and material stay owned by the world. */
export class EarthEffects {
  // A terrain revision is delivered just before its matching frame. Keep
  // a bounded sample until we can associate it with a live spell controller.
  private readonly edits=new Float32Array(256*5);
  private changed=0;
  private readonly scars:{x:number,z:number,u:number,w:number,start:number,quake:boolean,sand:boolean}[]=[];
  private readonly cuts=new Map<number,{x:number,z:number,start:number,sand:boolean,depth:number,slipped:boolean}>();
  private readonly ceilingDust:{x:number,y:number,z:number,age:number,seed:number}[]=[];
  private readonly slides:{x:number,z:number,vx:number,vz:number,due:number,seed:number}[]=[];
  private readonly vents:Vent[]=[];
  private readonly sites=new Map<number,{x:number,z:number,last:number}>();
  private readonly foundations:Foundation[]=[];
  onHeave?:(x:number,z:number,r:number)=>void;
  private readonly mark:Mark;
  private readonly light:Lamp;
  private readonly wind?:WindField;
  private readonly vfx:TributeVfx;
  private readonly debris:Fracture;
  private readonly biome:BiomeId;

  constructor(vfx:TributeVfx,debris:Fracture,biome:BiomeId,mark:Mark,light:Lamp,wind?:WindField) {
    this.wind=wind;
    this.vfx=vfx;
    this.debris=debris;
    this.biome=biome;
    this.mark=mark;
    this.light=light;
  }

  reset(){
    this.ceilingDust.length=this.vents.length=this.scars.length=this.slides.length=this.changed=0;
    this.cuts.clear();this.sites.clear();this.foundations.length=0;
  }

  deform(old:TerrainPlanes,next:TerrainPlanes,indices:Uint16Array,count:number) {
    const stride=Math.max(1,Math.ceil(count/224));
    for(let j=0;j<count && this.changed<256;j+=stride){
      const i=indices[j]!, loss=old.heights[i]!-next.heights[i]!;
      if(!loss)continue;
      const k=this.changed++*5;
      this.edits[k]=(i&255)*4;this.edits[k+1]=(i>>8)*4;
      this.edits[k+2]=old.heights[i]!*.5;
      this.edits[k+3]=loss*.5;
      this.edits[k+4]=old.types[i]!;
    }
  }

  excavate(p:TerrainPlanes,x:number,z:number,time:number,quake:boolean) {
    let pieces=0;
    for(let i=0;i<this.changed;i++){
      const k=5*i, loss=this.edits[k+3]!;
      const dx=wrappedDelta(this.edits[k]!,x),dz=wrappedDelta(this.edits[k+1]!,z);
      const r=Math.hypot(dx,dz);
      if(!loss || r>(quake?24:42) || (!quake && loss<0))continue;
      this.edits[k+3]=0;
      const u=x+dx,w=z+dz,h=this.edits[k+2]!,type=this.edits[k+4]!;
      const seed=hash(Math.floor(u*71+w*367+time*5)),a=Math.atan2(dz,dx)+.43*(seed-.5);
      const vx=Math.cos(a),vz=Math.sin(a);
      const sand=type===4 || type===5;
      const floor=terrainHeight(p,u,w),wet=this.vfx.liquidAt(p,u,w);
      if(!wet && loss>0 && !masonry(type)){
        const id=tile(u,w),previous=this.cuts.get(id);
        if(previous)previous.depth=Math.min(14,previous.depth+loss);
        else if(this.cuts.size<72)this.cuts.set(id,{x:u,z:w,start:time+.014*r+.2*seed,
          sand,depth:loss,slipped:false});
      }
      if(pieces>=10)continue;
      if(!wet && this.scars.length<144){
        this.scars.push({x:u,z:w,u:u+vx*3.8,w:w+vz*3.8,start:time,quake,sand});
      }
      if(pieces++<3)this.vfx.debrisContact(p,u,wet?.24:floor,w,1.31+seed,wet);
      if(wet)continue;
      const size=quake?.39+seed*.72:.53+seed*.9;
      const speed=quake?2.6:5+seed*7;
      this.debris.throw(u,Math.max(h,floor)+.32,w,sand?'sand':this.biome==='cave'?'basalt':'earth',
        size,seed,vx*speed,quake?3+seed*5:7+seed*9,vz*speed);
      if(this.slides.length<72 && seed>.45)
        this.slides.push({x:u+vx*2,z:w+vz*2,vx:-vx,vz:-vz,due:time+.27+.58*seed,seed});
    }
  }

  caveIn(p:TerrainPlanes,x:number,z:number,seed:number,age:number) {
    if(this.biome!=='cave')return;
    const roof={...p,heights:p.secondary};
    const a=seed*TAU, r=1+hash(Math.floor(seed*137))*5.5;
    // The roof and floor can already have met at the impact. Off the
    // central plug, find an exposed lip or skip this piece entirely.
    const ca=Math.cos(a),sa=Math.sin(a);
    let u=x+r*ca,w=z+r*sa,h=terrainHeight(roof,u,w);
    for(let step=0;h-terrainHeight(p,u,w)<2.5;step++){
      if(step===3)return;
      u+=ca*2.4;w+=sa*2.4;
      h=terrainHeight(roof,u,w);
    }
    this.vfx.debrisContact(p,u,h-.76,w,1.31,false);
    // Dust stays attached to the fractured roof as the heavier slabs fall.
    if(this.ceilingDust.length<18)this.ceilingDust.push({x:u,y:h-.63,z:w,age:0,seed});
    const slab=age>.14;
    this.debris.throw(u,h-.57,w,'basalt',slab?1.42+seed*1.62:.37,seed,
      Math.sin(a)*2,-1-seed*3,Math.cos(a)*2,7+seed*3);
    for(let i=0;i<3;i++)this.debris.throw(u,h-.56,w,'basalt',.24+.12*i,seed,
      Math.cos(a+i)*3,-4-i,Math.sin(a+i)*3);
  }

  castle(id:number,x:number,z:number,time:number){
    const site=this.sites.get(id);
    if(site){site.x=x;site.z=z;site.last=time;}
    else this.sites.set(id,{x,z,last:time});
  }

  // The first foundation is bare ground for most of its ascent. Detect
  // coherent upward edits near a live Castle shot, before the wall bit is
  // published. A rejected cast or a roof collapsing cannot start this.
  private lift(p:TerrainPlanes,eye:Vector3,time:number,dt:number){
    for(const [id,s] of this.sites){
      if(time-s.last>1.4){this.sites.delete(id);continue;}
      let left=16,right=-16,near=16,far=-16,count=0,base=0,sea=0;
      for(let k=0;k<this.changed*5;k+=5){
        if(this.edits[k+3]!>=0)continue;
        const dx=wrappedDelta(this.edits[k]!,s.x),dz=wrappedDelta(this.edits[k+1]!,s.z);
        if(dx*dx+dz*dz>16*16)continue;
        left=Math.min(left,dx);right=Math.max(right,dx);
        near=Math.min(near,dz);far=Math.max(far,dz);count++;
        base+=this.edits[k+2]!;
        if(this.edits[k+2]!<.25)sea++;
      }
      if(count<3)continue;
      const x=s.x+(left+right)*.5,z=s.z+(near+far)*.5;
      let b=this.foundations.find(q=>time-q.last<.35&&wrappedDelta(q.x,x)**2+wrappedDelta(q.z,z)**2<100);
      if(!b){
        if(this.foundations.length===3)this.foundations.shift();
        b={x,z,r:Math.min(12,Math.max(4,(right-left+far-near)*.25)),start:time,last:time,emit:-1,
          base:base/count,rise:0,wet:sea*2>=count && this.biome!=='cave',shore:0,drain:-1};
        this.foundations.push(b);
        this.onHeave?.(x,z,b.r);
      }
      b.last=time;
      b.rise=Math.max(b.rise,terrainHeight(p,x,z)-b.base);
    }
    for(let j=this.foundations.length-1;j>=0;j--){
      const b=this.foundations[j]!,age=time-b.start,tail=time-b.last;
      if(tail>2.95){this.foundations.splice(j,1);continue;}
      const x=eye.x+wrappedDelta(b.x,eye.x),z=eye.z+wrappedDelta(b.z,eye.z);
      if((x-eye.x)**2+(z-eye.z)**2>150**2)continue;
      const fade=Math.min(1,(2.95-tail)*.5),pulse=Math.floor(age*17);
      const y=terrainHeight(p,x,z);
      const damp:Color=[.46,.68,.82],soil:Color=this.biome==='day'?[.63,.42,.24]:[.43,.36,.32];
      if(b.rise>.2){
        this.faultLine(b,p,x,z,age,tail,dt);
        if(this.biome!=='cave')this.drain(b,p,x,z,age,tail,dt);
      }
      // Eject rock from the moving edge. Let it ricochet on the new slope.
      if(dt>0 && pulse!==b.emit && tail<.41){
        b.emit=pulse;
        for(let i=0;i<7;i++){
          const n=pulse*7+i+1,seed=hash(n*131),a=n*2.4;
          const u=Math.sin(a),v=Math.cos(a);
          const edge=b.r/Math.max(Math.abs(u),Math.abs(v));
          const r=edge+seed*3.8,px=x+r*u,pz=z+r*v,h=terrainHeight(p,px,pz);
          const speed=3+seed*8,wet=this.vfx.liquidAt(p,px,pz);
          if(wet && b.wet)continue;
          if(i===0)this.vfx.debrisContact(p,px,h+.2,pz,1.5,wet);
          this.debris.throw(px,h+.51,pz,i%3?'earth':'basalt',.26+hash(47*n)**2*1.34,seed,
            u*speed,3.2+hash(79*n)*10,v*speed,7+seed*7);
        }
      }
      // The rolling pressure front follows the new ground, including
      // the wet perimeter. A separate loose curtain drops down the walls.
      for(let i=0;i<49;i++){
        const a=i*2.4,seed=hash(17*i),u=Math.sin(a),v=Math.cos(a);
        const edge=b.r/Math.max(Math.abs(u),Math.abs(v));
        const r=edge+1.4+(5+7*seed)*(1-Math.exp(-1.4*age));
        const px=x+r*u,pz=z+r*v,h=terrainHeight(p,px,pz);
        const wet=this.vfx.liquidAt(p,px,pz);
        const life=age-.19*seed;
        if(life<=0)continue;
        const size=1.5+seed*1.85+Math.min(1.8,life)*1.36;
        const alpha=Math.min(1,life*6)*fade*Math.exp(-life*.43);
        this.mark(px,h+size*(.16+.17*seed+.14*life),pz,size,wet?damp:soil,alpha*.75,4,
          seed*19+life*.37,i-life*.91,-1);
        if(i%2===0||tail>1.34||b.wet)continue;
        const t=(age*.85+seed)%1,dx=x+u*(edge+1+t*3.6),dz=z+v*(edge+1+t*3.6);
        const bottom=terrainHeight(p,dx,dz);
        this.mark(dx,bottom+.42+Math.max(0,y-bottom)*(1-t*t),dz,1.7+1.78*t,soil,
          Math.sin(t*Math.PI)*Math.min(1,1.34-tail)*.67,4,seed*11,i+age*.81,-1);
      }
    }
  }

  // Sample the same square perimeter the native foundation lifts. Radial
  // cracks start at the moving toe, opening into ledges as the soil fails.
  private faultLine(b:Foundation,p:TerrainPlanes,x:number,z:number,age:number,tail:number,dt:number) {
    const pulse=Math.floor(age*17);
    const open=Math.min(1,b.rise*.24), fade=Math.min(1,Math.max(0,(2.91-tail)*.78));
    const rim=b.r+4;
    for(let i=0;i<20;i++){
      const s=hash(i*463+101),side=i%4,u=side===0?1:side===1?-1:0,v=side===2?1:side===3?-1:0;
      const k=(Math.floor(i/4)-2+s*.48-.24)*rim*.39;
      const a=x+k*v,c=z+k*u;
      const px=a+u*rim,pz=c+v*rim;
      if(this.vfx.liquidAt(p,px+u,pz+v))continue;
      let ax=px,az=pz;
      const extent=(1-Math.exp(-age*4))*(3+6*s);
      for(let j=1;j<=3;j++){
        const offset=hash(83*i+j*67)*1.62-.81;
        const bx=px+extent*j*u/3+offset*v,bz=pz+extent*j*v/3+offset*u;
        if(this.vfx.liquidAt(p,bx,bz)||masonry(p.types[tile(bx,bz)]!))break;
        this.mark(ax,terrainHeight(p,ax,az)+.115,az,(4-j)*.19*open,shale,.87*fade,7,
          bx,terrainHeight(p,bx,bz)+.115,bz);
        ax=bx;az=bz;
      }
      // Undercut the bank. Broad slabs roll away before loose gravel.
      if(dt>0 && pulse!==b.emit && pulse===Math.floor(s*5)+1){
        this.debris.throw(px,terrainHeight(p,px,pz)+.7,pz,'earth',1.65+s*1.94,s,
          u*(4+4*s),4+7*s,v*(4+4*s),14+s*6);
      }
      if(tail>1.42)continue;
      const t=(age*(.83+s*.26)+s*11)%1,run=b.r+.3+4.3*t;
      const tx=a+run*u,tz=c+run*v,top=terrainHeight(p,a+b.r*u,c+b.r*v);
      const floor=terrainHeight(p,px,pz);
      if(top-floor<1)continue;
      const h=Math.max(terrainHeight(p,tx,tz),top-(top-floor)*t*t);
      this.mark(tx,h+.23,tz,.32+.51*s,loam,Math.sin(t*Math.PI)*Math.min(1,1.42-tail),4,i,t,-1);
    }
  }

  // Follow the four actual faces, from ledge to waterline. Test the
  // outlets individually as the rising rock pushes the shoreline back.
  private drain(b:Foundation,p:TerrainPlanes,x:number,z:number,age:number,tail:number,dt:number) {
    const wet=(u:number,v:number)=>this.vfx.liquidAt(p,u,v);
    const edge=b.r+4, step=Math.floor(age*9);
    const advance=step!==b.drain && dt>0;
    const force=Math.min(1,b.rise*.19);
    const night=this.biome==='night';
    const water:Color=night?[.33,.59,.86]:[.73,1.15,1.23];
    for(let face=0;face<4;face++){
      const u=face===0?1:face===1?-1:0,v=face===2?1:face===3?-1:0;
      let reach=edge;
      while(reach<=edge+6 && !wet(x+reach*u,z+reach*v))reach++;
      if(reach>edge+6)continue;
      const px=x+reach*u,pz=z+reach*v;
      const contact=1<<face;
      if(advance && !(b.shore&contact) && b.rise>1.45){
        b.shore|=contact;
        this.vfx.sea.strike(px,pz,0,wet,1.72);
      }
      if(advance && step>0 && step<18 && step%4===face){
        this.vfx.sea.strike(px,pz,0,wet,(1.54-.065*step)*force);
      }
      for(let j=0;j<7;j++){
        const seed=hash(173*j+face*627+832);
        const shift=(j-3+.45*(seed-.5))*b.r*.29;
        const a=x+shift*v,c=z+shift*u;
        const floor=reach+seed*1.7;
        const tx=a+floor*u,tz=c+floor*v;
        if(!wet(tx,tz))continue;
        const lip=b.r+.14;
        const high=terrainHeight(p,a+lip*u,c+lip*v);
        if(high<1)continue;
        const fade=Math.min(1,Math.max(0,1.42+seed*1.36-tail))*force;
        if(fade<.01)continue;
        const r0=lip+(1.23+seed)*Math.min(1,age*3);
        const span=Math.min(1,age*2.7);
        let ax=a+lip*u,az=c+lip*v,ay=high+.35;
        // A shoulder rolls out first. Gravity accelerates the falling
        // sheet, then the moving foot breaks up into spray.
        for(let k=1;k<=4;k++){
          const q=span*k*.25,run=lip+(floor-lip)*q+(r0-lip)*q*(1-q);
          const off=.28*q*Math.sin(11*age+seed*9+k);
          const bx=a+u*run+v*off,bz=c+v*run+u*off;
          const by=Math.max(terrainHeight(p,bx,bz)+.19,high+.35-high*q*q);
          this.mark(ax,ay,az,(.41+.54*seed)*(1-.39*q)*(.32+.68*fade),
            water,.85*fade,-2,bx,by,bz);
          ax=bx;az=bz;ay=by;
        }
        const foam=fade*Math.min(1,Math.max(0,4*age-.82));
        this.mark(tx,.57+seed*.5,tz,1.74+seed,water,foam*.83,4,seed*7,age*1.4,-1);
        const t=(age*1.72+seed*3)%1;
        this.mark(tx+u*t*3,.32+6.1*t*(1-t),tz+v*t*3,.066+.072*seed,spume,foam*(1-t),1,
          tx+u*t*2.7,.26+6.1*(t-.075)*(1.075-t),tz+v*t*2.7);
      }
    }
    if(advance)b.drain=step;
  }

  // The map has already moved. Delay loose ledges and their topsoil by
  // distance from the epicentre, then let the pieces follow the new slope.
  private slump(p:TerrainPlanes,eye:Vector3,time:number) {
    for(const [id,b] of this.cuts){
      const age=time-b.start;
      if(age>=13){this.cuts.delete(id);continue;}
      if(age<0 || masonry(p.types[id]!))continue;
      const x=eye.x+wrappedDelta(b.x,eye.x),z=eye.z+wrappedDelta(b.z,eye.z);
      if(this.vfx.liquidAt(p,x+2,z+2))continue;
      const h=p.heights,a=h[id]!*.5,c=h[tile(x+4,z)]!*.5;
      const d=h[tile(x,z+4)]!*.5,e=h[tile(x+4,z+4)]!*.5;
      const dx=(a+d-c-e)*.5,dz=(a+c-d-e)*.5,slope=Math.hypot(dx,dz);
      if(slope<.92)continue;
      const seed=hash(id+361);
      const color:Color=b.sand?[.73,.47,.24]:this.biome==='cave'?[.26,.23,.26]:[.38,.24,.14];
      const alpha=.82*Math.min(1,age*4,(13-age)*.26,slope*.43,b.depth*.86);
      if(((id&255)+(id>>8))&1)this.mark(x,a,z,4,color,alpha,-3,c,d,e);
      else this.mark(x+4,c,z,-4,color,alpha,-3,a,e,d);
      if(b.slipped || age<.18+.57*seed || b.depth<.92)continue;
      b.slipped=true;
      if(seed<.51 || age>1.2)continue;
      const vx=dx/slope,vz=dz/slope,u=x+2-vx*1.47,w=z+2-vz*1.47;
      const top=terrainHeight(p,u,w),speed=1.8+Math.min(7,slope);
      if(this.vfx.liquidAt(p,u,w))continue;
      this.debris.throw(u,top+.46,w,b.sand?'sand':'stone',Math.min(1.93,.73+b.depth*.24),
        seed,vx*speed,.23,vz*speed,10);
      this.vfx.debrisContact(p,u,top,w,.58+seed,false);
      if(this.slides.length<72)this.slides.push({x:u+vx,z:w+vz,vx,vz,due:time+.41*seed,seed});
    }
  }

  private settle(p:TerrainPlanes,eye:Vector3,time:number) {
    this.changed=0;
    this.slump(p,eye,time);
    for(let j=this.slides.length-1;j>=0;j--){
      const b=this.slides[j]!;
      if(time<b.due)continue;
      this.slides.splice(j,1);
      const h=terrainHeight(p,b.x,b.z);
      if(!this.vfx.liquidAt(p,b.x,b.z))this.debris.throw(b.x,h+.5,b.z,
        this.biome==='cave'?'basalt':'stone',b.seed+.32,b.seed,b.vx*3,.45,b.vz*3,8);
    }
    let plumes=0;
    for(let j=this.scars.length-1;j>=0;j--){
      const b=this.scars[j]!, age=time-b.start;
      if(age>=8){this.scars.splice(j,1);continue;}
      const x=eye.x+wrappedDelta(b.x,eye.x),z=eye.z+wrappedDelta(b.z,eye.z);
      if((x-eye.x)**2+(z-eye.z)**2>145**2)continue;
      const u=x+(b.u-b.x),w=z+(b.w-b.z);
      const h=terrainHeight(p,x,z),y=terrainHeight(p,u,w);
      if(masonry(p.types[tile(x,z)]!)||this.vfx.liquidAt(p,x,z)||this.vfx.liquidAt(p,u,w))continue;
      const color:Color=b.quake?[.044,.029,.027]:b.sand?[.49,.29,.13]:
        this.biome==='day'?[.31,.17,.08]:[.094,.061,.051];
      // Follow the actual changed seam, leaving wet ground and masonry alone.
      // Bound the dust even on a long moving fault.
      if(age<1.36 && plumes<18){
        const t=age/1.36,drift=.52*t;
        const alpha=.43*Math.sin(t*Math.PI);
        this.mark(x+drift*(u-x),h+.24+1.88*t,z+drift*(w-z),.92+1.8*t,
          b.sand?[.51,.4,.25]:smoke,alpha,4,x+z,t,-1);
        plumes++;
      }
      this.mark(x,h+.09,z,b.quake?.28:1.05,color,.85*Math.min(1,(8-age)/3),7,u,y+.09,w);
    }
  }

  sink(p:TerrainPlanes,x:number,y:number,z:number,phase:number,dt:number,emit:boolean) {
    const wet=this.vfx.liquidAt(p,x,z);
    const h=wet?.24:terrainHeight(p,x,z);
    this.debris.vortex(x,y,z,false,dt);
    if(emit && dt){
      if(wet){
        // The hollow and the falling debris both
        // disturb the same wave patches as impacts and falling fragments.
        this.vfx.sea.strike(x,z,0,(u,w)=>this.vfx.liquidAt(p,u,w),.21);
        this.vfx.debrisContact(p,x,h,z,.48,true);
      }else{
        const a=phase*3.8,r=7.5;
        const u=x+r*Math.sin(a),w=z+r*Math.cos(a);
        const floor=terrainHeight(p,u,w);
        const leaf=(this.biome==='day'||this.biome==='night') && p.types[tile(u,w)]===3;
        if(!this.vfx.liquidAt(p,u,w) && !masonry(p.types[tile(u,w)]!)){
          this.debris.throw(u,floor+.28,w,leaf?'leaf':'earth',leaf?.42:.33,Math.abs(Math.sin(phase)),
            4*Math.cos(a),4,-4*Math.sin(a),1.67);
          this.vfx.debrisContact(p,u,floor,w,.49,false);
        }
      }
    }
    const hue:Color=wet?[.51,.84,1]:this.biome==='day'?[.57,.39,.21]:[.24,.19,.17];
    for(let i=0;i<25;i++){
      const t=(i*.617+phase*.18)%1,a=i*2.4+phase*1.37;
      const r=7.8*(1-t);
      const u=x+r*Math.sin(a),w=z+r*Math.cos(a);
      const base=this.vfx.liquidAt(p,u,w)?.24:terrainHeight(p,u,w);
      const height=base+(Math.max(base,y)-base+1)*t;
      const k=Math.sin(t*Math.PI);
      this.mark(u,height+.22,w,1.15*(.61+k),hue,k*(wet?.65:.52),4,i,t,-1);
    }
  }

  vent(id:number,x:number,z:number,time:number) {
    let vent=this.vents.find(v=>v.id===id && time-v.last<.3 &&
      wrappedDelta(x,v.x)**2+wrappedDelta(z,v.z)**2<16);
    if(!vent) {
      if(this.vents.length===4)this.vents.shift();
      vent={id,x,z,start:time,last:time,puff:-1,spray:-1};
      this.vents.push(vent);
    }
    vent.last=time;
  }

  update(p:TerrainPlanes,eye:Vector3,time:number,dt:number) {
    this.lift(p,eye,time,dt);
    this.settle(p,eye,time);
    for(let i=this.ceilingDust.length-1;i>=0;i--){
      const puff=this.ceilingDust[i]!;
      const t=puff.age+=dt;
      if(t>1.13){this.ceilingDust.splice(i,1);continue;}
      const x=eye.x+wrappedDelta(puff.x,eye.x),z=eye.z+wrappedDelta(puff.z,eye.z);
      const h=puff.y-2.4*t*t;
      if(h>terrainHeight(p,x,z))this.mark(x,h,z,.91+1.91*t,[.27,.24,.23],.41*(1-t/1.13),4,puff.seed,t,-1);
    }
    for(let i=this.vents.length-1;i>=0;i--){
      const v=this.vents[i]!, age=time-v.start;
      if(time-v.last>17){this.vents.splice(i,1);continue;}
      const x=eye.x+wrappedDelta(v.x,eye.x),z=eye.z+wrappedDelta(v.z,eye.z);
      if((x-eye.x)**2+(z-eye.z)**2>170**2)continue;
      this.erupt(p,v,x,z,age,time,dt);
    }
  }

  private coat(p:TerrainPlanes,x:number,z:number,age:number,hot:number) {
    const r=Math.min(6,1+Math.ceil(age*2.65));
    const cx=Math.floor(x/4),cz=Math.floor(z/4),h=p.heights;
    const pigment:Color=[x,z,age];
    for(let j=cz-r;j<=cz+r;j++)for(let i=cx-r;i<=cx+r;i++){
      const u=i*4,w=j*4;
      if((u+2-x)**2+(w+2-z)**2>24**2 || this.vfx.liquidAt(p,u+2,w+2) ||
          masonry(p.types[tile(u,w)]!))continue;
      const a=h[tile(u,w)]!*.5,b=h[tile(u+4,w)]!*.5;
      const c=h[tile(u,w+4)]!*.5,d=h[tile(u+4,w+4)]!*.5;
      if((i+j)&1)this.mark(u,a,w,4,pigment,hot,8,b,c,d);
      else this.mark(u+4,b,w,-4,pigment,hot,8,a,d,c);
    }
  }

  private erupt(p:TerrainPlanes,v:Vent,x:number,z:number,age:number,time:number,dt:number) {
    // The controller begins at the original elevation. Track the raised lip
    // around the hollow summit, even after the eruption controller retires.
    const fade=Math.min(1,(17-time+v.last)*.36);
    const hot=Math.exp(-.19*Math.max(0,time-v.last-2.4))*fade;
    const pulse=.92+.08*Math.sin(age*19.7);
    const near=age<5.4;
    const wind=this.wind?.uniforms.windDir.value;
    const breeze=Math.min(2.8,.62+(this.wind?.uniforms.windSpeed.value??1)*.57);
    const driftX=(wind?.x??.67)*breeze,driftZ=(wind?.y??.4)*breeze;
    const plume=near && dt>0 && time-v.puff>.087;
    const step=Math.floor(age*11);
    let crest=terrainHeight(p,x,z);
    for(let k=0;k<8;k++){
      const a=k*TAU/8;
      crest=Math.max(crest,terrainHeight(p,x+4*Math.cos(a),z+4*Math.sin(a)));
    }
    this.coat(p,x,z,age,hot);
    this.light(x,crest+1.3,z,heat,hot*pulse*1.31,35);
    this.mark(x,crest+.51,z,5.6,heat,hot*.6);
    if(plume){
      v.puff=time;
      this.vfx.vent(x,crest+.66,z,3.4*hot+.67);
      const a=step*2.4+v.id;
      const u=x+Math.sin(a)*7,w=z+Math.cos(a)*7;
      if(age<1.31 && !this.vfx.liquidAt(p,u,w)){
        this.vfx.debrisContact(p,u,terrainHeight(p,u,w),w,1.72,false);
        this.debris.throw(u,terrainHeight(p,u,w)+.72,w,'basalt',1.64,hash(step),
          Math.sin(a)*6,5,Math.cos(a)*6);
      }
      if(age<1.76){
        this.debris.throw(x,crest+1,z,'basalt',.81+hash(step)*.94,hash(step),9*Math.cos(a),
          10+hash(step*7)*13,9*Math.sin(a),6);
      }
    }
    // Launch from the lip at the time of ejection. Continuing to add
    // the rising terrain height to an airborne bomb would lift its arc.
    if(!v.bombs)v.bombs=[];
    if(plume && age<3.92){
      for(let j=0;j<2;j++){
        const n=step*2+j+v.id*31,a=n*2.4,speed=4.2+hash(n)*12;
        v.bombs.push({t:age,y:crest+1.3,dx:speed*Math.cos(a),dz:speed*Math.sin(a),
          vy:14+hash(n*47)*19,size:.34+hash(n*137)*.72});
      }
    }
    for(let i=v.bombs.length-1;i>=0;i--){
      const b=v.bombs[i]!,t=age-b.t,u=x+b.dx*t,w=z+b.dz*t;
      const h=b.y+b.vy*t-13.5*t*t,floor=terrainHeight(p,u,w);
      if(h<floor || t>4.5){
        if(h<floor && t>.16 && dt>0){
          const wet=this.vfx.liquidAt(p,u,w);
          if(wet){
            this.vfx.vent(u,.36,w,1.9,true);
            this.vfx.sea.strike(u,w,0,(a,c)=>this.vfx.liquidAt(p,a,c),.57*b.size);
          }
          else {
            this.debris.throw(u,floor+.37,w,'basalt',b.size,hash(i),b.dx*.24,3,b.dz*.24,15);
            if(b.size>.76)this.vfx.addScorch(u,w,floor);
          }
          this.vfx.debrisContact(p,u,floor+.21,w,b.size,wet);
        }
        v.bombs.splice(i,1);continue;
      }
      const fire=Math.max(.17,1-t*.31);
      this.mark(u,h,w,b.size,heat,1,3,i+t*6,b.t,fire);
      this.mark(u,h,w,b.size*3.2,heat,.7*fire);
      const q=Math.max(0,t-.105);
      this.mark(u,h,w,.29*b.size,heat,fire*.82,1,x+b.dx*q,b.y+b.vy*q-13.5*q*q,z+b.dz*q);
    }
    // Hot inner jet framed by cooling, sheared ash. Separate parcels
    // expand, lose incandescence and roll out over the top of the plume.
    for(let j=0;j<58;j++){
      const t=age-j*.091;
      if(t<0 || t>5.7)continue;
      const a=j*2.4+t*1.08,r=(1.28+hash(j*71)*2.21)*(1+t*.55);
      const shear=t*(.41+.37*t);
      const u=x+driftX*shear+r*Math.cos(a),w=z+r*Math.sin(a)+driftZ*shear;
      const h=crest+.82+10.8*t-.86*t*t+hash(37*j)*1.84;
      const strength=Math.min(1,t*6+.14)*(1-t/5.7)*Math.min(1,(5.6-j*.091));
      const core=Math.max(.001,1.14-.75*t-.24*hash(23*j)-Math.max(0,j-37)*.048);
      this.mark(u,h,w,3.7+t*2.13,heat,strength*.94,4,j*1.2+t*.58,j*3-t*.97,core);
      if(t<1.1)this.mark(u,h,w,4.1,heat,core*hot*.34);
      if(j%3===0)this.mark(u+r*.7,h+1.7,w,3.2+2.3*t,smoke,strength*.7,4,j,t,-1);
    }

    // A cooler mushrooming canopy decouples from the jet and drifts
    // downwind after the spatter has stopped. Ash settles out of it.
    for(let j=0;j<34;j++){
      const t=age-.143*j;
      if(t<.72 || t>10)continue;
      const a=j*2.4,seed=hash(j*617+51),spread=Math.min(16,t*1.67)*(.4+.74*seed);
      const offset=t*(.6+.24*t),rise=43*(1-Math.exp(-t*.52));
      const u=x+driftX*offset+Math.sin(a)*spread,w=z+driftZ*offset+Math.cos(a)*spread;
      const h=crest+rise+seed*5.6-1.36*Math.max(0,t-5);
      const alpha=Math.min(1,(t-.72)*.65,(10-t)*.28);
      this.mark(u,h,w,4.5+Math.min(t,7)*1.32,smoke,.64*alpha,4,j+1.61,seed*18-.64*t,-1);
      if(t<2)continue;
      const fall=(t-2)*(t-2)*(.55+.71*seed);
      if(h-fall>terrainHeight(p,u,w))this.mark(u,h-fall,w,.087+seed*.12,smoke,.72*alpha,1,
        u-.13*driftX,h-fall+.38,w-.13*driftZ);
    }

    // Carry a separate viscous front on each path. The amount delivered
    // by the vent, local slope and heat loss set the speed and width.
    const streams=v.flows??=Array.from({length:9},()=>({reach:.3,velocity:0,volume:.55,temperature:1}));
    // Follow locally downhill paths. Re-sample after each edit, including
    // shores newly uncovered by the lifting cone. Stop at the first pool.
    for(let n=0;n<9;n++){
      const a=n*TAU/9+v.id*.41+.39*(hash(n*47)-.5),dx=Math.cos(a),dz=Math.sin(a);
      let u=x,w=z,h=terrainHeight(p,x,z);
      // Begin on the crest facing this flow, never climb out of a caldera.
      for(let j=1;j<=5;j++){
        const y=terrainHeight(p,x+j*dx,z+j*dz);
        if(y>h){u=x+j*dx;w=z+j*dz;h=y;}
      }
      const flow=streams[n]!;
      const supply=(.69+.27*Math.sin(3.31*age+n*7)+.12*Math.cos(5*age+n))*hot;
      flow.volume+=(supply-flow.volume)*(1-Math.exp(-dt*2.2));
      flow.temperature*=Math.exp(-dt*(time-v.last>2.5?.21:.016));
      const length=17+Math.floor(hash(n*83)*11);
      const reach=Math.min(length,Math.ceil(flow.reach));
      let grade=0;
      for(let j=0;j<reach;j++){
        let nx=u,nz=w,nh=h+.038,score=Infinity;
        for(let k=-2;k<=2;k++){
          const b=a+k*.42+.49*Math.sin(j*.91+n*11);
          const tx=u+Math.cos(b)*1.51,tz=w+Math.sin(b)*1.51;
          const ty=terrainHeight(p,tx,tz);
          const cost=ty+.53*k*k;
          if(ty>h+.035 || cost>=score || masonry(p.types[tile(tx,tz)]!))continue;
          score=cost;nx=tx;nz=tz;nh=ty;
        }
        if(!Number.isFinite(score))break;
        const water=this.vfx.liquidAt(p,nx,nz);
        grade=Math.max(0,h-nh);
        const f=Math.min(1,flow.reach-j);
        nx=u+f*(nx-u);nz=w+f*(nz-w);nh=h+f*(nh-h);
        const strength=(.79+.4*flow.volume)*flow.temperature*(1-j/43)*(.79+.31*hash(n*197));
        const pool=1/(1+grade*1.9);
        const width=(1.07+.57*hash(n*61)+.56*pool+.69*flow.volume+.23*Math.cos(n*7+j))*(1-j/42);
        // Width, temperature and cooling are independent of camera angle.
        this.mark(u,h+.29,w,width,[strength,age,j+age*(.31+flow.velocity*.09)],fade,6,nx,nh+.29,nz);
        if(j===reach-1 && grade<.9 && strength>.12)
          this.mark(nx,nh+.43,nz,width*1.17,heat,.56*strength);
        if(j%4===0 && j>1)this.mark(u,h+.48,w,2.83,heat,.18*strength);
        if(j===6 && n%3===0)this.light(nx,nh+1,nz,heat,strength*.58,13);
        if(water){
          if(dt>0 && strength>.12 && time-v.spray>.125){
            v.spray=time;
            this.vfx.vent(nx,.35,nz,2.65,true);
            this.vfx.debrisContact(p,nx,.25,nz,1.32,true);
          }
          break;
        }
        u=nx;w=nz;h=nh;
      }
      const speed=(2.1+Math.min(5,grade*1.7))*(.5+flow.volume)*flow.temperature;
      flow.velocity+=(speed-flow.velocity)*(1-Math.exp(-dt*4.8));
      flow.reach=Math.min(length,flow.reach+dt*flow.velocity);
    }
  }
}
