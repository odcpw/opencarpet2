import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes, type WorldAssetManifest } from '../original-world-data';
import { masonry } from './building-materials';
import { batch, publish } from './architectural-batch';
import { address, footprint, grain, HouseFrame, interiorLight, pieceColor, sectionFade, type Member, type Section } from './house-frame';
import type { Fracture } from './fracture';
import type { BiomeId } from './atmosphere';

type Cause='wind'|'meteor'|'fire'|'quake'|'fall';
type Groups=WorldAssetManifest['terrain']['uv_groups'];
interface Site {
  frame:HouseFrame; age:number; cause:Cause; hitX:number; hitZ:number;
  airX:number; airZ:number; heat:number; cost:number; pending:number;
}
const clamp=(a:number)=>Math.max(0,Math.min(1,a));
const smooth=(a:number)=>clamp(a)**2*(3-2*clamp(a));
const winding=new THREE.Vector3(0,1,0);
const capacity=8192;

// The simulation owns the instant of removal. Everything below is a
// finite-lived picture of the old structure, with no collision or game state.
export class HouseCollapse {
  readonly pieces:THREE.InstancedMesh;
  readonly skins:THREE.InstancedMesh;
  readonly active:Site[]=[];
  private readonly claims=new Map<number,Site>();
  private readonly joint=new THREE.Matrix4();
  private readonly twist=new THREE.Matrix4();
  private readonly pose=new THREE.Matrix4();
  private readonly color=new THREE.Color();
  private readonly velocity=new THREE.Vector3();
  private readonly biome:BiomeId;
  private readonly groups:Groups;
  private readonly fracture:Fracture;
  private readonly hints:{cause:Cause,x:number,z:number,age:number,hand:boolean}[]=[];

  constructor(material:THREE.ShaderMaterial,panel:THREE.ShaderMaterial,biome:BiomeId,
    groups:Groups,fracture:Fracture){
    this.pieces=batch(new THREE.BoxGeometry(),material,capacity);
    this.skins=batch(new THREE.BoxGeometry(),panel,1024);
    this.biome=biome;this.groups=groups;this.fracture=fracture;
  }
  // The architecture scan visits the closest tiles first. Keep only the
  // nearest few frames, never a second copy of an entire village.
  private readonly nearby=new Map<number,HouseFrame>();
  private readonly queue:HouseFrame[]=[];
  private readonly candidates:number[]=[];
  scan(i:number,p:TerrainPlanes){
    const x=i&255,z=i>>8;
    const roof=(id:number)=>p.types[id]===21||p.types[id]===22;
    if(this.candidates.length<8&&!roof(address(x-1,z))&&!roof(address(x,z-1)))
      this.candidates.push(i);
  }
  plan(p:TerrainPlanes){
    this.queue.length=0;
    let used=0;
    for(const i of this.candidates){
      const site=footprint(i,p);
      if(!site)continue;
      let frame=this.nearby.get(i);
      if(!frame||frame.site.w!==site.w||frame.site.d!==site.d||!frame.matches(p)){
        frame=new HouseFrame(site,p,this.groups,this.biome);
        this.nearby.set(i,frame);
      }
      this.queue.push(frame);
      this.candidates[used++]=i;
      if(used===4)break;
    }
    this.candidates.length=used;
    for(const i of this.nearby.keys())if(!this.candidates.includes(i))this.nearby.delete(i);
    this.candidates.length=0;
  }
  prepare(){
    if(!this.queue.length)return;
    const end=performance.now()+.38;
    let slices=8;
    do{
      if(this.queue[0]!.builder.next().done)this.queue.shift();
    }while(this.queue.length&&--slices&&performance.now()<end);
  }
  remove(i:number,old:TerrainPlanes,next:TerrainPlanes){
    if(this.claims.has(i))return true;
    const site=footprint(i,old,next);
    if(!site)return false;
    const {x,z,w,d}=site;
    const key=address(x,z);
    let frame=this.nearby.get(key);
    this.nearby.delete(key);
    // Check every input again against the last intact publication. The
    // hit may have arrived during preparation or after a shutter changed.
    if(!frame||frame.site.x!==x||frame.site.z!==z||frame.site.w!==w||frame.site.d!==d||!frame.matches(old))
      frame=new HouseFrame(site,old,this.groups,this.biome);
    while(!frame.builder.next().done){ /* Finish the same ordered build on a cold hit. */ }
    const cost=frame.sections.reduce((n,q)=>n+q.members.length,0);
    // Reserve complete frames. Oversized groups use the ordinary debris path.
    if(cost+this.active.reduce((n,h)=>n+h.cost,0)>capacity||
        this.active.length>=10)return false;
    const h:Site={frame,cost,cause:'fall',age:0,hitX:frame.cx,hitZ:frame.cz,
      airX:0,airZ:0,heat:0,pending:0};
    for(let j=-1;j<=d;j++)for(let k=-1;k<=w;k++)this.claims.set(address(x+k,z+j),h);
    this.active.push(h);
    return true;
  }
  private clearClaims(h:Site){
    for(const [cell,owner] of this.claims)if(owner===h)this.claims.delete(cell);
  }
  private incomplete(h:Site,p:TerrainPlanes){
    const {x,z,w,d}=h.frame.site;
    for(let j=-1;j<=d;j++)for(let k=-1;k<=w;k++){
      if(masonry(p.types[address(x+k,z+j)]!))return true;
    }
    return false;
  }
  rebuild(i:number){
    for(let j=this.active.length-1;j>=0;j--){
      const {x,z,w,d}=this.active[j]!.frame.site;
      if((((i&255)-x+1)&255)<=w+1&&(((i>>8)-z+1)&255)<=d+1){
        this.clearClaims(this.active[j]!);
        this.active.splice(j,1);
      }
    }
  }
  // Spell sprites can arrive after the terrain under them has fallen.
  // Only the former volume of a freshly removed building can confirm
  // such a contact. A burst over open ground remains an air burst.
  struck(p:TerrainPlanes,x:number,y:number,z:number){
    return this.active.some(h=>{
      const {cx,cz,site}=h.frame;
      return h.age<.28&&
        Math.abs(wrappedDelta(x,cx))<=site.w*2+4&&Math.abs(wrappedDelta(z,cz))<=site.d*2+4&&
        y>=site.base-1&&y<=site.top+3&&!this.incomplete(h,p);
    });
  }
  impact(cause:Cause,x:number,z:number,hand=false){
    if(this.hints.length>=24)this.hints.shift();
    this.hints.push({cause,x,z,age:0,hand});
  }
  flow(h:Site,x:number,z:number,heat:number,dt:number){
    const k=clamp(dt*6);
    h.airX+=(x-h.airX)*k;h.airZ+=(z-h.airZ)*k;
    h.heat=Math.max(h.heat,clamp(heat));
  }
  private locate(h:Site){
    const {cx,cz,site}=h.frame;
    const {cause,hitX,hitZ}=h;
    let best=Infinity;
    for(const s of this.hints){
      const x=wrappedDelta(s.x,cx),z=wrappedDelta(s.z,cz);
      const r=Math.hypot(Math.max(0,Math.abs(x)-site.w*2),Math.max(0,Math.abs(z)-site.d*2));
      const range=s.hand?6:s.cause==='quake'?46:s.cause==='meteor'?28:s.cause==='wind'?16:8;
      const score=r/range+s.age*1.6+(s.hand?.74:0);
      if(r>range||score>=best)continue;
      best=score;h.cause=s.cause;h.hitX=cx+x;h.hitZ=cz+z;
    }
    // Arrival times only depend on the chosen hit and the intact frame.
    if(cause!==h.cause||hitX!==h.hitX||hitZ!==h.hitZ)
      for(const q of h.frame.sections)q.time=0;
  }
  // Stagger by distance to impact. The stripped side of the roof
  // exposes the bents before their feet and supporting walls give way.
  private start(h:Site,q:Section){
    const {stage,course,seed,pivot:p}=q;
    const f=h.frame,dx=p.x-h.hitX,dz=p.z-h.hitZ;
    q.distance=Math.hypot(dx,dz);
    const r=clamp(q.distance/(Math.hypot(f.site.w,f.site.d)*3.8));
    if(h.cause==='quake')return .08+r*.85+seed*.36+
      (stage==='wall'?.35*(1-course):stage==='post'?.18:stage==='deck'?.56:1);
    if(h.cause==='meteor')return .02+r*.58+seed*.22+(stage==='post'?.36:0);
    if(h.cause==='fire')return .05+r*2.2+seed*.48+(stage==='wall'?1.23:stage==='post'?.94:.25);
    if(h.cause!=='wind')return r*.99+seed*.47+(stage==='post'?.87:stage==='roof'?0:.59);
    switch(stage){
      case 'roof':return .035+r*.78+seed*.22;
      case 'truss':return .87+r*.98+seed*.32;
      case 'deck':return (course?1.28:3.24)+r*.88+seed*.41;
      case 'wall':{
        const front=clamp(.5+((p.x-f.cx)*(h.hitX-f.cx)+(p.z-f.cz)*(h.hitZ-f.cz))/
          (4*Math.hypot(f.site.w,f.site.d)*Math.max(1,Math.hypot(h.hitX-f.cx,h.hitZ-f.cz))));
        return (course?2.91:.78)+(1-front)*(course?1.88:2.44)+seed*.35;
      }
      case 'post':return 2.89+1.41*r+seed*.46;

    }
  }
  private motion(h:Site,q:Section,t:number,speed:number){
    const {pivot:p,axis,stage,seed}=q;
    const wind=h.cause==='wind',blast=h.cause==='meteor',shake=h.cause==='quake';
    const roof=stage==='roof',deck=stage==='deck',wall=stage==='wall';
    const dx=p.x-h.hitX,dz=p.z-h.hitZ,r=Math.hypot(dx,dz,3);
    const lift=wind&&roof,fall=t*t;
    const dir=deck?(p.x>h.frame.cx?1:-1):wall?(shake?-1:1):seed>.5?1:-1;
    const angle=dir*(wall?1.28:deck?.87:roof?1.67:1.04)*fall;
    const sway=shake?Math.sin(h.age*29)*.39*(1-t):0;
    this.joint.makeRotationAxis(axis,angle);
    if(lift)this.joint.premultiply(this.twist.makeRotationAxis(winding,fall*.84));
    const weight=wall?.37:deck?.64:1;
    const spin=wind?weight*(roof?6:2):0;
    const reach=blast?7:wind&&wall?1.3:0;
    const x=(dx*reach-dz*spin)/r+h.airX*.31*weight;
    const z=(dz*reach+dx*spin)/r+h.airZ*.31*weight;
    const y=lift?6+seed*3:blast?3+seed*2:stage==='truss'?-3.65:deck?-.16:shake?-1.2:-.39;
    this.joint.setPosition(p.x+x*fall+sway,p.y+y*fall,p.z+z*fall-sway*.42);
    this.velocity.set(x*speed,y*speed,z*speed);
    if(wall){this.velocity.x-=axis.z*3*dir;this.velocity.z+=axis.x*3*dir;}
  }

  private split(h:Site,q:Section){
    const {stage,members,seed}=q;
    const loft=h.cause==='wind'&&stage==='roof';
    let stone=0,wood=0,plaster=0;
    for(const m of members){
      const kind=m.material;
      if(kind==='light')continue;
      if(kind==='stone'&&stone++>=3||kind==='wood'&&wood++>=(stage==='wall'?1:2)||
          kind==='plaster'&&plaster++>=1)continue;
      if(kind==='wood'&&stage==='roof'&&wood>1)continue;
      this.pose.multiplyMatrices(this.joint,m.form);
      const variation=grain(Math.floor(seed*100000)+stone*97+wood*23+plaster*9+m.row);
      this.fracture.release(this.pose,kind,this.velocity,variation,loft);
    }
    if(stage==='wall'&&seed<.34){
      const e=this.joint.elements;
      this.fracture.vfx?.masonryBreak(e[12]!,e[13]!,e[14]!,false);
    }
    q.released=true;
  }
  private draw(m:Member,q:Section,h:Site,x:number,z:number,t:number,day:number,rest=false){
    const skin=m.layer>=0,mesh=skin?this.skins:this.pieces;
    if(mesh.count>=mesh.instanceMatrix.count)return;
    const a=this.pose;
    if(!rest||skin){
      a.multiplyMatrices(this.joint,m.form);
      a.elements[12]+=x;a.elements[14]+=z;
      mesh.setMatrixAt(mesh.count,a);
    }
    const fade=sectionFade(t,q.seed);
    const color=this.color;
    if(skin)color.setRGB(m.layer,m.row+fade*.75,m.mirror);
    else{
      pieceColor(color,m,q,day,fade);
      if(q.stage==='deck'&&h.frame.site.w>=3&&h.frame.site.d>=3){
        const px=rest?m.form.elements[12]!+this.joint.elements[12]!+x:a.elements[12]!;
        const pz=rest?m.form.elements[14]!+this.joint.elements[14]!+z:a.elements[14]!;
        const dx=px-x-h.frame.cx,dz=Math.abs(pz-z-h.frame.cz)-(h.frame.site.d*2-.71)*.64;
        const glow=(1-fade)*(1-smooth((h.age-3.15)*.97))/(1+.24*(dx*dx+dz*dz));
        color.r+=glow*.84;color.g+=glow*.24;color.b+=glow*.032;
      }
      if(m.material==='wood'||m.material==='plaster'){
        const soot=clamp(h.heat+(h.cause==='fire'?.61:0));
        color.multiplyScalar(1-soot*.69);
        color.r+=soot*.33*(1-t);
      }
    }
    mesh.setColorAt(mesh.count++,color);
  }
  // Footings and fallen timbers follow the *new* terrain, including
  // later craters. They have no collision and disappear on rebuilding.
  private ruins(h:Site,p:TerrainPlanes,ox:number,oz:number){
    const {x,z,w,d}=h.frame.site;
    const end=1-smooth((h.age-38)/4);
    const rubble=(px:number,pz:number,width:number,depth:number,height:number,
        yaw:number,shade:number,amount:number)=>{
      if(amount<=0||this.pieces.count>=capacity)return;
      const floor=terrainHeight(p,px,pz);
      if(this.fracture.vfx?.liquidAt(p,px,pz))return;
      const a=this.pose.makeRotationY(yaw);
      a.scale(this.velocity.set(width,height*amount,depth));
      a.setPosition(px+ox,floor+height*amount*.29-.04,pz+oz);
      this.pieces.setMatrixAt(this.pieces.count,a);
      this.pieces.setColorAt(this.pieces.count++,this.color.setHex(shade,THREE.LinearSRGBColorSpace));
    };
    const settle=smooth(h.age- (h.cause==='wind'?2.97:.79))*end;
    for(let j=-1;j<=d;j++)for(let k=-1;k<=w;k++){
      if(j>=0&&j<d&&k>=0&&k<w)continue;
      const seed=grain(address(x+k,z+j)*397);
      const px=(x+k)*4+2,pz=(z+j)*4+2;
      const yaw=(j===-1||j===d?0:Math.PI/2)+seed*.12;
      for(let u=-1;u<=1;u+=2){
        rubble(px+u*Math.cos(yaw),pz-u*Math.sin(yaw),1.96,1.63,1+seed*1.7+u*.45,
          yaw,seed>.43?0x94785c:0x715844,end);
      }
      rubble(px,pz,2.8,1.21,2+seed*2.8,yaw+seed*.45,0x9a8066,settle);
      if(seed>.58)rubble(px+(h.frame.cx-px)*.29,pz+(h.frame.cz-pz)*.29,
        4.7+seed*2,.61,.86,yaw+seed*5,0x58351e,settle);
    }
  }
  update(dt:number,eye:THREE.Vector3,p:TerrainPlanes){
    const step=Math.min(.1,Math.max(0,dt));
    this.pieces.count=this.skins.count=0;
    for(let j=this.active.length-1;j>=0;j--){
      const h=this.active[j]!,f=h.frame;
      if(h.age<.16)this.locate(h);
      if(h.age===0&&this.claims.size){
        // A partial loss exposes only the removed skins. Carry them
        // across the next publication. If the rest stays up, drop just
        // those pieces and never create floors or a ruined foundation.
        if(this.incomplete(h,p)){
          h.pending+=step;
          const x=eye.x+wrappedDelta(f.cx,eye.x)-f.cx,z=eye.z+wrappedDelta(f.cz,eye.z)-f.cz;
          for(const q of f.sections){
            if(q.cell<0||masonry(p.types[q.cell]!))continue;
            this.motion(h,q,h.pending,.6);
            if(h.pending>.2)this.split(h,q);
            else for(const m of q.members)this.draw(m,q,h,x,z,0,.83);
          }
          if(h.pending>.2){this.clearClaims(h);this.active.splice(j,1);}
          continue;
        }
        this.clearClaims(h);
      }
      h.age+=step;
      if(h.age>42){this.active.splice(j,1);continue;}
      const dx=wrappedDelta(f.cx,eye.x),dz=wrappedDelta(f.cz,eye.z);
      const ox=eye.x+dx-f.cx,oz=eye.z+dz-f.cz;
      const visible=dx*dx+dz*dz<172*172;
      const speed=h.cause==='wind'?1:h.cause==='meteor'?.31:.68;
      let alive=false;
      for(const q of f.sections){
        if(q.released)continue;
        if(!q.time)q.time=this.start(h,q);
        const span=(h.cause==='meteor'?.27:h.cause==='quake'?.46:.68)*(.77+q.seed*.42);
        const t=clamp((h.age-q.time)/span);
        if(t===0){
          // Waiting sections are rigid, with only a shared lateral
          // shake. No velocity is consumed until a section splits.
          const sway=h.cause==='quake'?Math.sin(h.age*29)*.39:0;
          this.joint.makeTranslation(q.pivot.x+sway,q.pivot.y,q.pivot.z-sway*.42);
        }else this.motion(h,q,t,1.24/span);
        if(t>=1){this.split(h,q);continue;}
        alive=true;
        if(!visible)continue;
        const distance=q.distance;
        const dark=q.stage==='deck'&&!q.course?1.08:0;
        const opened=smooth((h.age/speed-.14-distance*.021-dark)*1.28);
        const light=interiorLight(this.biome)+(this.biome==='day'?.58*opened:0);
        const rest=t===0&&this.pieces.count*16+q.rest!.length<=this.pieces.instanceMatrix.array.length;
        if(rest){
          const mesh=this.pieces,matrices=mesh.instanceMatrix.array;
          matrices.set(q.rest!,mesh.count*16);
          if(h.cause==='quake'||ox!==0||oz!==0){
            // Add the shake and world wrap before narrowing to Float32.
            let at=mesh.count*16;
            for(const m of q.members)if(m.layer<0){
              matrices[at+12]=m.form.elements[12]!+this.joint.elements[12]!+ox;
              matrices[at+14]=m.form.elements[14]!+this.joint.elements[14]!+oz;
              at+=16;
            }
          }
          if(q.tint && light===interiorLight(this.biome) && !h.heat && h.cause!=='fire'){
            mesh.instanceColor!.array.set(q.tint,mesh.count*3);
            mesh.count+=q.tint.length/3;
            // Painted faces are in a separate stream, still in member order.
            if(q.tint.length!==q.members.length*3)
              for(const m of q.members)if(m.layer>=0)this.draw(m,q,h,ox,oz,t,light);
            continue;
          }
        }
        for(const m of q.members)this.draw(m,q,h,ox,oz,t,light,rest);
      }
      if(!alive){f.sections.length=0;h.cost=0;}
      if(visible)this.ruins(h,p,ox,oz);
      h.airX*=1-step*2;h.airZ*=1-step*2;h.heat*=1-step*.38;
    }
    for(let j=this.hints.length-1;j>=0;j--){
      if((this.hints[j]!.age+=step)>.32)this.hints.splice(j,1);
    }
    publish(this.pieces);publish(this.skins);
  }
  reset(){
    this.queue.length=this.candidates.length=0;this.nearby.clear();
    this.active.length=this.hints.length=0;
    this.claims.clear();
    this.pieces.count=this.skins.count=0;
    publish(this.pieces);publish(this.skins);
  }
  dispose(){
    this.reset();
    for(const m of [this.pieces,this.skins]){m.geometry.dispose();m.dispose();}
  }
}
