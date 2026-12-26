import * as THREE from 'three';
import type { TerrainPlanes } from '../original-world-data';
import { cell } from './living-habitat';
import type { RealmGround } from './realm-ground';

const SIDE=256, BLOCK=16, GRID=SIDE/BLOCK;
const REACH=5;
const DX=[1,1,0,-1,-1,-1,0,1], DZ=[0,1,1,1,0,-1,-1,-1];
const square=(v:number)=>v*v;
const limit=(v:number)=>Math.max(0,Math.min(255,Math.round(v)));
const land=(id:number)=>id<7 || (id>=35 && id<=151);

/**
 * Short-range D8 drainage on the live terrain. Follow the steepest descent
 * for at most five cells, with diagonal distances measured on the ground.
 * No flow crosses a divide or runs through an occupied foundation. This is
 * a presentation field. No water is added to the simulation.
 *
 * R accumulated runoff, G rockfall deposits, B concavity, A grass cover.
 */
export class LivingRunoff {
  readonly pixels=new Uint8Array(SIDE*SIDE*4);
  readonly texture=new THREE.DataTexture(this.pixels,SIDE,SIDE);
  private readonly outlet=new Int32Array(SIDE*SIDE);
  private readonly drop=new Uint8Array(SIDE*SIDE);
  private readonly dirty=new Uint8Array(GRID*GRID).fill(1);
  private readonly reroute=new Uint8Array(SIDE*SIDE).fill(1);
  private readonly repaint=new Uint8Array(SIDE*SIDE).fill(1);
  private readonly starts=new Uint16Array(SIDE*SIDE);
  private count=SIDE*SIDE;
  private full=true;

  readonly ground?: RealmGround;

  constructor(ground?: RealmGround) {
    for(let k=0;k<this.count;k++) this.starts[k]=k;
    this.ground=ground;
    this.texture.minFilter=this.texture.magFilter=THREE.LinearFilter;
    this.texture.wrapS=this.texture.wrapT=THREE.RepeatWrapping;
    this.texture.onUpdate=()=>{this.full=false;};
  }

  // Each upstream contribution travels along one path for at most
  // REACH steps. Repaint both the old path and its replacement.
  private trace(k:number) {
    for(let step=0;step<=REACH && k>=0;step++) {
      this.repaint[k]=1;
      k=this.outlet[k]!;
    }
  }

  invalidate(at:number) {
    // A changed height can redirect a neighbour, then all its downstream
    // cells. Nothing beyond this halo depends on the edit.
    const x=at&255,z=at>>8,r=1+REACH;
    // Only these nine outlets use the changed cell as input. Trace
    // before any routes change, including across the two map seams.
    for(let v=z-1;v<=z+1;v++) for(let u=x-1;u<=x+1;u++) {
      const k=cell(u,v);
      if(this.reroute[k]) continue;
      this.reroute[k]=1;
      this.starts[this.count++]=k;
      this.trace(k);
    }
    for(let j=(z-r)>>4;j<=(z+r)>>4;j++) for(let i=(x-r)>>4;i<=(x+r)>>4;i++)
      this.dirty[(i&15)+GRID*(j&15)]=1;
  }

  private route(x:number,z:number,p:TerrainPlanes,water:Uint8Array) {
    const k=cell(x,z), at=k*4, tile=p.types[k]!;
    this.outlet[k]=-1;
    this.drop[k]=0;
    if(water[k] || !land(tile)) {
      this.pixels.fill(0,at,at+4);
      return;
    }
    let grade=0, bowl=0, green=0;
    const h=p.heights[k]!;
    for(let i=0;i<8;i++) {
      const n=cell(x+DX[i]!,z+DZ[i]!);
      if(!land(p.types[n]!)) continue;
      const delta=h-p.heights[n]!;
      const scale=(i&1) ? Math.SQRT1_2 : 1;
      bowl-=Math.max(-9,Math.min(9,delta))*scale;
      if(delta*scale>grade) {
        grade=delta*scale;
        this.outlet[k]=n;
      }
    }
    // Sample incident cells so a bank or a turf edge has the same coverage
    // on either side of a shared vertex.
    for(let j=z-1;j<=z;j++) for(let i=x-1;i<=x;i++) {
      const t=p.types[cell(i,j)]!;
      if(this.ground) green+=this.ground.turf[t]!;
      else if(t===3) green+=1;
      else if(t===1 || t===2) green+=.41;
      else if(t>=35 && t<=151) green+=.61;
    }
    this.drop[k]=limit(grade);
    this.pixels[at+2]=limit(128+bowl*5.6);
    this.pixels[at+3]=limit(green*63.75);
  }

  // Gather from strictly higher points. The short depth bound makes
  // partial and whole-map solves identical, even after a crater is raised.
  private gather(x:number,z:number,steps:number,amount:number) {
    const k=cell(x,z);
    for(let i=0;i<8;i++) {
      const a=x+DX[i]!,b=z+DZ[i]!,n=cell(a,b);
      if(this.outlet[n]!==k) continue;
      const steep=Math.max(0,this.drop[n]!-6);
      this.water+=amount;
      this.rock+=Math.min(1,steep*.085)*square(amount);
      if(steps>1) this.gather(a,b,steps-1,amount*.74);
    }
  }

  private water=0;
  private rock=0;
  update(p:TerrainPlanes,water:Uint8Array): number {
    const flags=this.dirty;
    let cells=0;
    for(let i=0;i<this.count;i++) {
      const k=this.starts[i]!;
      this.reroute[k]=0;
      this.route(k&255,k>>8,p,water);
    }
    if(this.count<this.starts.length)
      for(let i=0;i<this.count;i++) this.trace(this.starts[i]!);
    this.count=0;
    for(let i=0;i<flags.length;i++) {
      if(!flags[i]) continue;
      flags[i]=0;
      const x=(i%GRID)*BLOCK,z=Math.floor(i/GRID)*BLOCK;
      for(let v=z;v<z+BLOCK;v++) {
        for(let u=x;u<x+BLOCK;u++) {
          const k=cell(u,v);
          if(!this.repaint[k]) continue;
          this.repaint[k]=0;
          if (water[k] || !land(p.types[k]!)) continue;
          this.water=this.rock=0;
          this.gather(u,v,REACH,1);
          const resting=1/(1+square(this.drop[k]!*.19));
          this.pixels[4*k]=limit(255*this.water/(this.water+3.4)*(.57+.43*resting));
          this.pixels[4*k+1]=limit(315*this.rock*resting);
        }
        if(!this.full) this.texture.addUpdateRange((v*SIDE+x)*4,BLOCK*4);
      }
      cells+=BLOCK*BLOCK;
    }
    if(this.texture.updateRanges.length>64) {
      this.texture.clearUpdateRanges();
      this.full=true;
    }
    if(cells) this.texture.needsUpdate=true;
    return cells;
  }

  dispose() { this.texture.dispose(); }
}
