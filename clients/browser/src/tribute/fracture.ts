import * as THREE from 'three';
import { terrainHeight, wrappedDelta, type TerrainPlanes } from '../original-world-data';
import { batch, publish } from './architectural-batch';
import type { TributeVfx } from './vfx';

const LIMIT=448, PANELS=96;
type Material='stone'|'earth'|'basalt'|'clay'|'wood'|'plaster'|'leaf'|'sand';
const tint={stone:0xbfa487,earth:0x876243,basalt:0x615963,clay:0xb96743,wood:0x613e25,
  plaster:0xe0c39f,leaf:0x8b9b3e,sand:0xe0ad72};

function fragment() {
  return {
    p:new THREE.Vector3(), v:new THREE.Vector3(), size:new THREE.Vector3(),
    spin:new THREE.Vector3(), angles:new THREE.Euler(), basis:new THREE.Quaternion(),
    hinge:0, float:0, resting:false, carried:0, material:'stone' as Material, life:0, age:0, layer:-1, row:0, flip:1, seed:0, bounce:0,
  };
}

// Only visual fragments have velocity here. They sample the current ground
// and water on every step and never write to a terrain plane or actor.
export class Fracture {
  readonly rocks: THREE.InstancedMesh;
  readonly blocks: THREE.InstancedMesh;
  readonly panels: THREE.InstancedMesh;
  private readonly pool=Array.from({length:LIMIT+PANELS},fragment);
  private readonly overflow=fragment();
  private cursor=0;
  private panel=0;
  private readonly pose=new THREE.Object3D();
  private readonly color=new THREE.Color();
  private readonly axis=new THREE.Vector3();
  private readonly offset=new THREE.Vector3();
  private readonly tangent=new THREE.Vector3();
  private readonly basis=new THREE.Matrix4();
  private readonly flat=new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1,0,0),Math.PI/2);
  private readonly long=new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0,0,1),Math.PI/2);
  private count=0;
  vfx?: TributeVfx;

  constructor(material:THREE.ShaderMaterial, panel:THREE.ShaderMaterial) {
    this.rocks=batch(new THREE.DodecahedronGeometry(.5),material,LIMIT);
    this.blocks=batch(new THREE.BoxGeometry(),material,LIMIT);
    this.panels=batch(new THREE.BoxGeometry(),panel,PANELS);
  }

  private take(x:number,y:number,z:number,kind:Material,size:number,seed:number,panel=false) {
    // A burst of wall fractures can arrive in one tick. Look for a free
    // slot, then settled rubble, before replacing anything still airborne.
    const limit=panel?PANELS:LIMIT, offset=panel?LIMIT:0;
    const budget=panel ? 16 : 24;
    const start=panel?this.panel:this.cursor;
    let best=Infinity,slot=start;
    for(let i=0;i<budget;i++){
      const j=(start+i)%limit, q=this.pool[offset+j]!;
      if(q.life<=0){slot=j;best=-1;break;}
      const rank=(q.carried>0?300:0)+(Math.abs(q.v.y)>1?50:0)+
        (q.material==='clay'?18:0)+q.size.x*2+q.life*.3-q.age;
      if(rank<best){best=rank;slot=j;}
    }
    if(panel)this.panel=(slot+1)%limit;else this.cursor=(slot+1)%limit;
    if(best>=280 || (best>=50 && (panel || size<.5)))return this.overflow;
    const b=this.pool[offset+slot]!;
    if(b.life<=0) this.count++;
    b.p.set(x,y,z);
    b.material=kind;
    b.seed=seed;
    b.hinge=b.float=b.carried=b.age=b.bounce=0; b.resting=false;
    b.life=3+seed*3;
    b.layer=-1;
    b.angles.set(seed*2,seed*61,seed*9);
    b.basis.identity();
    b.spin.set(4+seed*6,seed*6-3,6-seed*10);
    const flat=kind==='clay'||kind==='plaster'||kind==='leaf';
    b.size.set(size,size*(flat?.19:.61+seed*.28),size*(kind==='wood'?.19:.65));
    if(kind==='wood') b.size.y=size*.14;
    return b;
  }

  throw(x:number,y:number,z:number,kind:Material,size:number,seed:number,vx:number,vy:number,vz:number,life?:number) {
    const b=this.take(x,y,z,kind,size,seed);
    b.v.set(vx,vy,vz);
    if(life!==undefined)b.life=life;
  }

  // Take over a broken joint in its current pose. Divide long members
  // along the grain, leaving masonry blocks at their cut dimensions.
  release(form:THREE.Matrix4,kind:'wood'|'clay'|'stone'|'plaster',
    velocity:THREE.Vector3,seed:number,lift:boolean){
    const e=form.elements;
    const longest=Math.hypot(e[0]!,e[1]!,e[2]!);
    const pieces=kind==='clay'?(seed>.32?3:2):kind==='wood'&&longest>6?2:1;
    for(let j=0;j<pieces;j++){
      const grit=(seed+j*.413)%1;
      const b=this.take(0,0,0,kind,1,grit);
      if(b===this.overflow)return;
      form.decompose(b.p,b.basis,b.size);
      b.angles.set(0,0,0);
      b.p.addScaledVector(this.axis.setFromMatrixColumn(form,0),(j+.5)/pieces-.5);
      b.size.x=Math.min(5.7,b.size.x/pieces);
      if(kind==='wood'){
        // Keep the long dimension along local X so a post lands flat.
        if(b.size.y>b.size.x){
          b.basis.multiply(this.long);
          b.size.set(Math.min(b.size.y,5.5),b.size.x,b.size.z);
        }
        b.size.x*=.57+grit*.43;
        b.size.z=Math.min(.81,b.size.z);
      }
      if(kind==='clay'){
        b.p.addScaledVector(this.axis.setFromMatrixColumn(form,1),grit*.51-.25);
        b.basis.multiply(this.flat);
        b.size.set(b.size.x*(.32+grit*.39),b.size.z*.6,b.size.y*(.33+grit*.37));
        b.spin.multiplyScalar(1.38-grit*.67);
      }
      if(kind==='plaster')b.size.set(.64+grit,.39+grit*.4,.18);
      b.v.copy(velocity);
      b.v.x+=(grit-.5)*4;
      b.v.y+=kind==='clay'?(grit-.6)*10:grit*2;
      b.v.z+=Math.sin(18*grit)*2;
      b.spin.multiplyScalar(kind==='stone'?.43:.72);
      if(lift)b.carried=1.5+grit;
      b.life=12+grit*10;
    }
  }

  // Local X follows the painted U axis, Y points up the slope. Keep the
  // outward normal on mirrored fronts and mirror the artwork with it.
  detach(origin:THREE.Vector3,right:THREE.Vector3,down:THREE.Vector3,layer:number,seed:number) {
    const out=this.axis.crossVectors(right,down).normalize();
    if(out.y<0)out.negate();
    const width=right.length(), height=down.length();
    if(width<.1||height<.1)return;
    const y=down.clone().normalize().negate();
    const x=new THREE.Vector3().crossVectors(y,out).normalize();
    const flip=x.dot(right)<0?-1:1;
    this.basis.makeBasis(x,y,out);
    for(let j=0;j<2;j++){
      const roof=layer===0;
      const b=this.take(origin.x,origin.y,origin.z,roof?'clay':'stone',1,seed,true);
      if(b===this.overflow)continue;
      b.p.addScaledVector(right,.5).addScaledVector(down,.25+.5*j).addScaledVector(out,.13);
      b.size.set(width*.985,height*.49,roof?.18:.44);
      b.basis.setFromRotationMatrix(this.basis);
      b.layer=layer; b.flip=flip; b.row=j;
      b.v.copy(out).multiplyScalar(1.7+3*seed+(1-j)*1.9);
      b.v.y+=1.2+seed;
      b.angles.set(0,0,0);
      b.spin.set((2-j)*(.81+seed),.39-seed,.32-seed);
      b.life=roof?12+seed*4:5+seed;
      // A face folds about its surviving edge before the joint lets go.
      b.hinge=(roof?.09:.036)+.13*seed+(roof?j:1-j)*.076;
      b.spin.x*=roof?1.33:1.07;
      if(j===0 && (roof || seed>.52)){
        const beam=this.take(b.p.x,b.p.y,b.p.z,'wood',width*.89,seed);
        if(beam!==this.overflow){
          beam.basis.copy(b.basis);
          beam.angles.set(0,0,0);
          beam.v.copy(b.v).multiplyScalar(.66);
          beam.spin.set(1.65*seed,2.1-seed,.73);
          beam.life=15+seed*7;
        }
      }
    }
  }

  vortex(x:number,y:number,z:number,wind:boolean,dt:number,strength=1,open?:(x:number,y:number,z:number)=>boolean) {
    if(!this.count || !dt)return;
    for(const b of this.pool){
      if(b.life<=0 || b.layer>=0 && !wind)continue;
      const dx=wrappedDelta(x,b.p.x),dz=wrappedDelta(z,b.p.z);
      const r=Math.sqrt(dx*dx+dz*dz+.12);
      const roof=b.material==='clay';
      const altitude=b.p.y-y;
      const loose=roof || b.material==='wood' || b.material==='leaf';
      const radius=wind&&loose?13.5:10;
      if(r>radius || altitude< -14 || altitude>(wind?26:14))continue;
      if(open && !open(b.p.x,b.p.y,b.p.z))continue;
      b.resting=false;
      if(wind)b.hinge=0;
      const response=b.material==='leaf'?1.4:b.material==='wood'||b.material==='sand'?1:
        b.material==='stone'||b.material==='basalt'?.26:roof?.97:.78;
      const coupling=wind?1-Math.exp(-dt*strength*response*(roof?14:9)):Math.min(1,dt*10);
      const pull=coupling*(1-r/(radius+1));
      if(wind && loose && r<radius*.86){
        b.carried=2.2+b.seed*1.6;
        b.life=Math.max(b.life,16+6*b.seed);
        b.spin.x+=pull*(3.6+3*b.seed-b.spin.x);
        b.spin.z+=pull*(4-8*b.seed-b.spin.z);
      }
      // Shear the outer edge. A wide, tumbling tile can repeatedly
      // fall out of the fast core and re-enter the lower updraft.
      const slip=Math.sin(b.age*(2.7+b.seed)+b.seed*19);
      const ceiling=roof?7+10*b.seed:b.material==='leaf'?18:6;
      const inward=wind?1.4+r*1.23-3.8*slip:4+r;
      const spin=wind?-(8+Math.min(5,r)+2*slip)*strength:3.5;
      b.v.x+=((dx*inward+dz*spin)/r-b.v.x)*pull;
      b.v.z+=((dz*inward-dx*spin)/r-b.v.z)*pull;
      b.v.y+=((wind?(18+3.2*slip-Math.max(0,altitude-ceiling)*2.13)*response:4+(y-b.p.y)*3)-b.v.y)*pull;
      if(!wind && r<1.3)b.life=Math.min(b.life,.2);
    }
  }

  // Separate courses as the roof flexes. Do this before publishing any
  // instances so neither a one-frame hole nor duplicate pieces appear.
  private readonly slots=new Uint16Array(6);
  private stripRoof(b:ReturnType<typeof fragment>){
    // Reserve all six pieces before releasing the panel. A busy village
    // can exhaust the pool halfway through a split.
    let available=0;
    for(let n=0;n<48 && available<6;n++){
      const index=(this.cursor+n)%LIMIT,q=this.pool[index]!;
      if(q.life<=0 || (q.resting && q.carried<=0 && q.age>1))this.slots[available++]=index;
    }
    if(available<6)return;
    const rotation=this.pose.quaternion.setFromEuler(b.angles).premultiply(b.basis);
    const spin=this.axis.copy(b.spin).applyQuaternion(b.basis);

    for(let i=0;i<6;i++){
      const seed=(b.seed+i*.618)%1;
      const off=this.offset.set((i%3-1)*b.size.x/3,(i<3?-.25:.25)*b.size.y,0).applyQuaternion(rotation);
      this.cursor=this.slots[i]!;
      const old=this.pool[this.cursor]!;
      if(old.life>0){old.life=0;this.count--;}
      const tile=this.take(b.p.x+off.x,b.p.y+off.y,b.p.z+off.z,'clay',1,seed);

      tile.size.set(b.size.x*.322,.16,Math.min(b.size.y*.48,1.85));
      tile.basis.copy(rotation);tile.angles.set(Math.PI/2,0,0);
      tile.v.copy(b.v).add(this.tangent.crossVectors(spin,off).clampLength(0,8));
      tile.spin.addScaledVector(b.spin,.7);
      tile.carried=b.carried;tile.life=b.life+seed*5;
    }
    b.life=0;this.count--;
  }

  reset() {
    for(const b of this.pool)b.life=0;
    this.cursor=this.panel=this.count=0;
    this.blocks.count=this.panels.count=this.rocks.count=0;
  }

  update(dt:number,eye:THREE.Vector3,planes:TerrainPlanes) {
    if(!this.count)return;
    const step=Math.min(.1,Math.max(0,dt));
    if(step)for(let i=LIMIT;i<this.pool.length;i++){
      const b=this.pool[i]!;
      if(b.life>0 && b.layer===0 && b.carried>0 && b.age>.28+.91*b.seed &&
        b.v.lengthSq()>22 && b.seed<.83)this.stripRoof(b);
    }
    this.rocks.count=this.blocks.count=this.panels.count=0;
    let impacts=0;
    for(const b of this.pool) {
      if(b.life<=0)continue;
      const {p,v,spin,size,material,seed}=b;
      b.age+=step;
      b.life-=step;
      const leaf=material==='leaf', panel=b.layer>=0;
      const pose=this.pose;
      const slices=step>.034?3:step>.017?2:1;
      if(b.resting && (v.lengthSq()>.11 ||
          Math.abs(p.y-terrainHeight(planes,p.x,p.z)-Math.min(.42,size.y*.45))>.09))b.resting=false;
      for(let s=0;s<slices && step && !b.resting && b.life>0;s++){
        const h=step/slices;
        if(b.hinge>0){
          // Integrate the rotation around the long timber axis. The lower
          // panel gives way before the upper one on a masonry wall.
          const d=Math.min(h,b.hinge);
          b.hinge-=d;
          const angle=spin.x*d*(1+3*b.age);
          this.axis.set(0,-size.y*.5,0).applyEuler(b.angles);
          b.angles.x+=angle;
          this.offset.set(0,-size.y*.5,0).applyEuler(b.angles);
          p.add(this.axis.sub(this.offset).applyQuaternion(b.basis));
          continue;
        }
        b.carried=Math.max(0,b.carried-h);
        // Broad tiles autorotate and slow as they fall out of the updraft.
        if(b.carried>0){
          const drag=Math.min(1,h*(.49+Math.abs(Math.cos(b.angles.x))*.7));
          v.x-=v.x*drag;v.z-=v.z*drag;
          if(v.y<0)v.y-=v.y*drag*1.55;
        }
        v.y-=(leaf?5:b.carried>0&&material==='clay'?15:27)*h;
        p.addScaledVector(v,h);
        b.angles.x+=h*spin.x; b.angles.y+=h*spin.y; b.angles.z+=h*spin.z;
        const floor=terrainHeight(planes,p.x,p.z);
        const radius=panel?.33:Math.min(.42,size.y*.45);
        if(p.y>floor+radius+.25)continue;
        if(this.vfx?.liquidAt(planes,p.x,p.z) && p.y<=.25+radius) {
          if(!b.float && impacts++<5)this.vfx.debrisContact(planes,p.x,.24,p.z,Math.min(1.8,size.x),true);
          if((material==='wood'||leaf) && b.float<7){
            b.float+=h;
            p.y=.26+.07*Math.sin(b.age*4+seed*12);
            v.y=0;v.x*=1-h*1.3;v.z*=1-h*1.3;
            spin.multiplyScalar(1-h*3);
            b.angles.z*=1-h*3;
            b.angles.x*=1-h*2;
            b.life=Math.min(b.life,7-b.float);
            continue;
          }
          b.life=0; break;
        }
        if(p.y>floor+radius)continue;
        p.y=floor+radius;
        if(v.y>=0)continue;
        const hard=v.y< -3;
        if(hard && !b.bounce++ && (size.x>.62||panel) && impacts++<7)
          this.vfx?.debrisContact(planes,p.x,floor,p.z,Math.min(1.8,size.x),false);
        if(panel && material==='clay' && b.carried>0 && hard && b.bounce===1){
          v.y=-v.y*.32;v.x*=.68;v.z*=.68;spin.multiplyScalar(.66);
          continue;
        }
        if(panel && (hard||b.age>.37)){
          // A section breaks again on its first solid landing.
          const roof=material==='clay';
          const n=roof?5:7;
          for(let j=0;j<n;j++) {
            const a=seed*17+j*2.4, k=.7+j*.34;
            const brick=this.take(p.x,p.y,p.z,material,roof?.67+j*.165:.45+.13*j,(j/7+seed)%1);
            if(brick===this.overflow)continue;
            if(!roof)brick.size.multiply(this.axis.set(1.45,.72,1));
            const offset=(j/(n-1)-.5)*size.x;
            brick.p.add(this.offset.set(offset,.1,0).applyQuaternion(b.basis));
            brick.v.set(v.x*.3+k*Math.cos(a),1.6+j*.58,v.z*.3+k*Math.sin(a));
            brick.life=17+seed*10+j*.63;
          }
          b.life=0;break;
        }
        if(!panel) {
          if(!hard)b.carried=0;
          const dx=terrainHeight(planes,p.x-.5,p.z)-terrainHeight(planes,p.x+.5,p.z);
          const dz=terrainHeight(planes,p.x,p.z-.5)-terrainHeight(planes,p.x,p.z+.5);
          const drag=hard?.64:Math.exp(-h*7);
          const k=15*h/Math.max(1,Math.abs(dx),Math.abs(dz));
          v.set((v.x+dx*k)*drag,hard?-v.y*(material==='stone'||material==='basalt'?.37:.19):0,(v.z+dz*k)*drag);
          spin.multiplyScalar(drag);
          if(!hard) {
            spin.x+=v.z*h*6; spin.z-=v.x*h*6;
            if(v.lengthSq()<.029 && dx*dx+dz*dz<.08 && b.age>.55){
              v.set(0,0,0);spin.set(0,0,0);b.resting=true;
              if(material==='clay'||leaf||material==='wood'){
                b.basis.identity();b.angles.x=dz;b.angles.z=-dx;
              }
            }
          }
        }
      }
      if(b.life<=0){this.count--;continue;}
      const mesh=panel?this.panels:material==='stone'||material==='wood'||material==='clay'||leaf?this.blocks:this.rocks;
      pose.position.set(eye.x+wrappedDelta(p.x,eye.x),p.y,eye.z+wrappedDelta(p.z,eye.z));
      pose.quaternion.setFromEuler(b.angles).premultiply(b.basis);
      pose.scale.copy(size).multiplyScalar(Math.min(1,b.life*2));
      pose.updateMatrix();
      mesh.setMatrixAt(mesh.count,pose.matrix);
      // Integer part selects the painted course. The fraction carries
      // a short decay clock for the individual lamps on the falling panel.
      if(panel)this.color.setRGB(b.layer,b.row+.75*Math.min(1,b.age/.64),b.flip);
      else this.color.setHex(tint[material],THREE.LinearSRGBColorSpace).multiplyScalar(.68+seed*.38);
      mesh.setColorAt(mesh.count++,this.color);
    }
    publish(this.blocks);publish(this.rocks);publish(this.panels);
  }

  dispose(){
    for(const m of [this.rocks,this.blocks,this.panels]){m.dispose();m.geometry.dispose();}
    (this.panels.material as THREE.ShaderMaterial).dispose();
  }
}
