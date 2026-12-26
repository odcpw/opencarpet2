import {Region,wrap,dt} from './elemental-field.mjs';
import {terrainHeight} from '../original-world-data';
import {explosion} from './living-combustion';
import {masonry} from './building-materials';
import {openSolver} from './franken.mjs';
const ember=[2.8,.44,.058],mist=[.75,.9,1],spark=[.47,.95,2.55],dust=[.47,.31,.17];
const scale={leaf:1,sand:.91,plaster:.54,clay:.37,wood:.63,earth:.4,basalt:.13,stone:.16};
const sat=a=>Math.max(0,Math.min(a,1));

export class ElementalPhysics {
  get backend(){return this.api?'FrankenSim':'local';}
  regions=[];free=[];sample={};
  wakes=[];films=[];
  traces=[];
  attach(w){
    if(this.world===w||!w.planes||!w.magic||!w.terrain.lastPlanes)return;
    this.world=w;
    this.clear(w.magic);
    openSolver().then(api=>{
      if(this.world!==w)return;
      if(!this.regions.length&&!this.free.length){
        const region=new Region(0);
        region.prepare(api,this.ground);
        this.free.push(region);
      }
      this.api=api;
    }).catch(error=>console.warn('Using local surface kernels',error));
  }
  detach(w){
    if(w!==this.world)return;
    this.clear(w.magic);
    this.free.length=0;
    this.world=this.api=undefined;
  }
  clear(magic){
    if(magic!==this.world?.magic)return;
    this.lastGround=undefined;this.shots=new WeakMap();this.fireTick=this.contactTick=undefined;
    this.traces.length=this.wakes.length=this.films.length=0;
    this.free.push(...this.regions);this.regions.length=0;
    this.clock=this.alpha=this.pending=0;

    this.totals={wasmSteps:0,vortexSamples:0,wetCells:0,conductingFaces:0,fireInputs:0,funnelInputs:0,fire:[0,0,0],meteor:0,bolt:0,blast:0,wet:0,whirl:0,
      foundations:0,fogCharge:0,carriedFire:0,carriedAsh:0,cleared:0,damp:0,steam:0,chargedMist:0,hotWhirl:0,wetWhirl:0,swept:0,stone:0,shed:0,water:0};
  }
  // Reference the current damage geometry. Neither cell data nor sprite
  // orientations are ever written back, including the wrapped map seam.
  ground=(x,z)=>{
    const w=this.world,p=w.planes,s=this.sample;
    const tile=(Math.floor(x/4)&255)+256*(Math.floor(z/4)&255);
    s.type=p.types[tile];s.wall=masonry(s.type);
    s.cave=w.biome==='cave';s.liquid=!!w.terrain.waterData[tile];
    s.height=s.liquid?.24:terrainHeight(p,x,z);
    return s;
  };
  patch(x,z){
    let best,near=11*11;
    for(const r of this.regions){
      const d=wrap(x-r.x)**2+wrap(z-r.z)**2;
      if(d<near){near=d;best=r;}
    }
    if(!best){
      if(this.regions.length===3){
        best=this.regions.reduce((a,b)=>a.life<b.life?a:b);
        if(best.life>1.8&&best.age<.3)return;
      }else{
        best=this.free.pop()??new Region(this.regions.length);
        this.regions.push(best);
      }
      best.start(x,z,this.api,this.totals);
    }
    best.surfaces(this.world.planes,this.ground);
    return best;
  }
  source(x,y,z,r,h,p,q,grit,fire=false){
    const w=this.world,eye=w.camera.position;
    if(wrap(x-eye.x)**2+wrap(z-eye.z)**2>155**2||Math.abs(this.ground(x,z).height-y)>6)return;
    const a=this.patch(x,z);
    if(!a)return;
    if(fire)a.solver?.inject(wrap(x-a.x),wrap(z-a.z),0,h);
    a.deposit(x,z,r,h,p,q,0,grit);
    if(this.ground(x,z).liquid)this.totals.wet++;

  }
  track(m,c){
    if(m!==this.world?.magic)return;
    const f=this.world.frame;
    const hand=c.owner===f.spellViewer?f.windHands?.find(h=>h?.model===0):null;
    this.shots.set(c,{tier:hand?.tier??0,player:!!hand,clearance:c.y-this.ground(c.x,c.z).height});
  }
  fire(m,c){
    if(m!==this.world?.magic)return;
    // A fireball can be born and hit a slope between sprite frames.
    // The preceding carrier remains observable even in a single-tick
    // flight. Reject sky expiry, distant shots and vertical near misses.
    const frame=this.world.frame;
    if(frame.tick-c.tick>4n)return;
    let x=c.x,z=c.z,y=c.y;
    const ground=this.ground(x,z).height;
    if(c.dy<0 && Math.hypot(c.dx,c.dz)<10){
      const f=sat((y-ground)/-c.dy);
      x+=c.dx*f;z+=c.dz*f;y+=c.dy*f;
    }
    const shot=this.shots.get(c);
    // The final horizontal flight sample may be just outside a wall.
    // The terrain revision can arrive before or after the projectile
    // disappears. Follow the last segment into confirmed masonry. A
    // later revision will ground the same hot cells on the new rubble.
    const prior=this.lastGround;
    if(prior&&c.dy===0&&y-ground>3.15){
      const steps=Math.min(32,Math.ceil(Math.hypot(c.dx,c.dz)*2));
      for(let i=1;i<=steps;i++){
        let hi=i/steps;
        if(terrainHeight(prior,x+c.dx*hi,z+c.dz*hi)<y)continue;
        // Find the first crossing on steep slopes without an altitude
        // tolerance that would depend on the spacing of the samples.
        let lo=(i-1)/steps;
        for(let j=0;j<6;j++){
          const t=(lo+hi)*.5;
          if(terrainHeight(prior,x+c.dx*t,z+c.dz*t)<y)lo=t;else hi=t;
        }
        const u=x+c.dx*hi,v=z+c.dz*hi;
        const tile=(Math.floor(u/4)&255)+256*(Math.floor(v/4)&255);
        const now=this.ground(u,v).height;
        if(masonry(prior.types[tile])&&now<=y+.25){x=u;y=now;z=v;}
        break;
      }
    }
    const surface=this.ground(x,z).height;
    if(Math.abs(y-surface)>3.15){
      // A one-tick impact can lower the terrain in the very packet
      // that removes the projectile. Use the observed pre-edit clearance.
      const single=shot&&!c.dx&&!c.dy&&!c.dz;
      const drop=single&&shot.player?Math.min(3.5,Math.max(0,this.world.sourceCamera.z/64-c.y)):0;
      if(!single||Math.abs(shot.clearance)>3.15+drop||y<=surface)return;
      y=surface;
    }
    if(shot?.player)this.contactTick=frame.tick;
    this.ignite(x,y,z,shot?.tier??0,shot?.player);
  }
  // A fast camera can receive a cooldown and splash without either
  // projectile frame. Accept only a fresh same-owner contact while the
  // local Fireball hand is firing. Never extrapolate from the cooldown.
  recover(m){
    const w=this.world,f=w.frame;
    if(this.fireTick===f.tick)return;
    this.fireTick=f.tick;
    if(this.contactTick!==undefined&&f.tick-this.contactTick<=2n)return;
    const hand=f.windHands?.find(h=>h?.model===0);
    if(!hand)return;
    let firing=false;
    for(const c of m.carriers.values()){
      if(c.family!==0||c.owner!==f.spellViewer)continue;
      if(c.phase===1)return;
      if(c.phase===3&&m.time-c.since<.16)firing=true;
    }
    if(!firing)return;
    const v=w.vfx;
    for(const s of f.sprites){
      if(s.source!==f.spellViewer)continue;
      const x=s.x/64,z=s.y/64;
      const last=v.byEntity[s.entity]-1;
      if(last>=0&&v.previous?.sprites[last]?.baseTmap===s.baseTmap)continue;
      if(Math.abs(s.z/64-this.ground(x,z).height)>3.15)continue;
      if(!explosion(s)&&!(s.renderParameter===244&&s.baseTmap===186&&v.liquidAt(w.planes,x,z)))continue;
      this.ignite(x,s.z/64,z,hand.tier??0,true);
      this.contactTick=f.tick;
      return;
    }
  }
  ignite(x,y,z,tier,player){
    if(player)this.totals.fire[tier]++;
    const w=this.world,m=w.magic,eye=w.camera.position;
    if(wrap(x-eye.x)**2+wrap(z-eye.z)**2>155**2)return;
    const s=this.ground(x,z),water=s.liquid&&!s.cave;
    w.terrain.architecture?.houses?.impact('fire',x,z);
    if(this.traces.length>=18)this.traces.shift();
    this.traces.push({x,z,water,tier,start:m.time,seed:(x*.37+z*.93+m.time*3)%53,
      shore:water?m.shoreline(x,z,9):null});
    const grassy=!s.liquid && s.type===3;
    this.aftermath(x,s.height,z,water?'steam':'fire',.78+.17*tier,grassy?9:6);
    if(grassy){
      const debris=w.terrain.architecture?.fracture;
      for(let j=0;j<4+tier;j++){
        const a=2.4*j+x,speed=2.9+tier+j*.5;
        debris?.throw(x,s.height+.43,z,'leaf',.28+j*.034,j*.14,
          Math.cos(a)*speed,5.3+j,Math.sin(a)*speed,4.6);
      }
    }
    this.source(x,y,z,[3.6,4.1,6.4][tier],[.94,.77,2.55][tier],[2.6,2.9,5.8][tier],0,.31,true);
  }
  flare(m,eye){
    let crowns=0;
    for(let n=this.traces.length-1;n>=0;n--){
      const b=this.traces[n],t=m.time-b.start;
      if(t>=1.34){this.traces.splice(n,1);continue;}
      const x=eye.x+wrap(b.x-eye.x),z=eye.z+wrap(b.z-eye.z);
      const s=this.ground(x,z),y=s.height,scale=.84+.21*b.tier;
      if(b.water){
        if(s.liquid&&t<.6&&crowns++<2)m.fireCrown(x,z,t,.21+.05*b.tier,b.seed,b.shore);
        continue;
      }
      if(s.liquid&&!s.cave)continue;
      const glow=Math.exp(-t*4.7);
      if(t<.73){
        m.light(x,y+.71,z,ember,glow*scale*1.46,9.4*scale);
        m.refract(x,y+.7+t*2,z,(1.64+1.28*t)*scale*sat(2.6-3.6*t));
      }
      for(let j=0;j<10+b.tier*3;j++){
        const a=b.seed+j*2.4,r=(.42+.29*(j%4))*scale;
        const u=Math.cos(a)*r,w=Math.sin(a)*r;
        if(j<5){
          const d=t-.068*j;
          if(d<=0||d>.95)continue;
          const alpha=sat(d*11)*sat(1.43-1.5*d);
          m.mark(x+u*(1.4-d),y+.16+d*(4.5+r),z+w*(1.4-d),scale*(1.3+d*1.54),
            ember,alpha*.83,4,a+d*1.5,j*7-d*2,Math.max(.001,1.57-2.2*d));
        }else{
          const lift=5+j%7,fall=t*(lift-10*t);
          if(fall<0)continue;
          const px=x+u*t*5.1,pz=z+w*t*5.1,py=y+.32+fall;
          if(terrainHeight(this.world.planes,px,pz)>py)continue;
          m.mark(px,py,pz,.1+r*.06,ember,sat(1.37-t*1.5),1,px-u*.23,py-.045*(lift-20*t),pz-w*.23);
        }
      }
    }
  }
  aftermath(x,y,z,kind,scale,life){
    const m=this.world.magic,eye=this.world.camera.position;
    if(wrap(x-eye.x)**2+wrap(z-eye.z)**2>155**2)return;
    if(kind==='steam'&&this.world.biome!=='cave' &&
        !this.films.some(f=>m.time-f.start<.4 && wrap(f.x-x)**2+wrap(f.z-z)**2<9)){
      if(this.films.length>=6)this.films.shift();
      this.films.push({x,z,r:5.7*scale,start:m.time});
    }
    // A volley can deliver a dozen contacts into the same few metres
    // in a fraction of a second. Keep every heat input and trajectory,
    // but let contacts in the same pocket share their entrained air.
    if(this.wakes.some(w=>w.kind===kind && m.time-w.born<.27 && w.scale>=scale*.84 &&
      wrap(x-w.x)**2+wrap(z-w.z)**2<15 && Math.abs(y-w.y)<3))return;
    const count=kind==='ash'?2:5;
    while(this.wakes.length+count>56)this.wakes.shift();
    for(let j=0;j<count;j++){
      const seed=j*2.4+x+z+m.time;
      const a=Math.cos(seed),b=Math.sin(seed);
      this.wakes.push({x:x+a*.5*scale,z:z+b*.5*scale,y:y+.52,vx:a*scale,vz:b*scale,vy:1.24+.27*j,
        born:m.time,start:m.time+.17*j,life:life*(.65+.09*j),kind,seed,scale,opacity:1,heat:kind==='fire'?1:0});
    }
  }

  dry(m,eye){
    const p=this.world.planes,h=p.heights;
    for(let n=this.films.length-1;n>=0;n--){
      const b=this.films[n],age=m.time-b.start;
      if(age>11){this.films.splice(n,1);continue;}
      const x=eye.x+wrap(b.x-eye.x),z=eye.z+wrap(b.z-eye.z);
      const r=b.r*sat(age*3.2)*sat((12-age)*.19);
      if(r<.21)continue;
      const rgb=[x,z,r],alpha=.59*sat((11-age)*.19);
      for(let j=Math.floor((z-r)/4);j<=(z+r)/4;j++)for(let i=Math.floor((x-r)/4);i<=(x+r)/4;i++){
        const u=4*i,v=4*j,s=this.ground(u+2,v+2);
        if(s.liquid||s.wall||s.height>2.9)continue;
        const k=(j&255)*256,l=((j+1)&255)*256,o=i&255,t=(i+1)&255;
        const a=h[k+o]*.5,b=h[k+t]*.5,c=h[l+o]*.5,d=h[l+t]*.5;
        if((i+j)&1)m.mark(u,a,v,4,rgb,alpha,-4,b,c,d);
        else m.mark(u+4,b,v,-4,rgb,alpha,-4,a,d,c);
        this.totals.damp++;
      }
    }
  }

  front(b,radius,force){
    const field=b.blast,prev=b.lastRadius??0;
    b.lastRadius=radius;
    if(!field||!this.wakes.length||radius<=prev)return;
    for(const w of this.wakes){
      if(w.front===b || w.start>=b.start || Math.abs(w.y-b.y)>12)continue;
      const k=field.arrival(wrap(w.x-b.x),wrap(w.z-b.z));
      if(k<0||field.distance[k]>radius||field.distance[k]+.65<prev)continue;
      w.front=b;
      const p=field.pixels,impulse=force*p[k*4+1]/255;
      w.vx+=impulse*(p[k*4+2]-128)*.12;
      w.vz+=impulse*(p[k*4+3]-128)*.12;
      w.vy+=impulse*2;w.opacity*=1-.49*impulse;
      this.totals.cleared++;
    }
  }

  // A short-lived airborne parcel outlasts the impact that launched it.
  // Its source surface is rechecked whenever the map changes under it.
  drift(m,eye,wind,elapsed){
    const d=Math.min(.1,Math.max(0,elapsed));
    for(let n=this.wakes.length-1;n>=0;n--){
      const b=this.wakes[n],age=m.time-b.start;
      if(age<0)continue;
      if(age>=b.life||b.opacity<.035){this.wakes.splice(n,1);continue;}
      const s=this.ground(b.x,b.z);
      const steam=b.kind==='steam',ash=b.kind==='ash';
      if(b.y<s.height-1.2){this.wakes.splice(n,1);continue;}
      if(s.liquid&&!s.cave)b.heat=0;
      let u=wind.dirX*wind.speed,v=wind.dirZ*wind.speed,rise=ash?5.7:steam?2.7:1.1;
      let charge=0,spin=0;
      // Use the nearest live patch once, even across two overlapping
      // footprints. Its velocity includes the FrankenSim vortex samples.
      let patch,cell,range=Infinity;
      for(const r of this.regions){
        const i=r.at(b.x,b.z);
        if(i<0)continue;
        const dist=wrap(b.x-r.x)**2+wrap(b.z-r.z)**2;
        if(dist<range){range=dist;patch=r;cell=i;}
      }
      if(patch){
        const a=patch.a,i=cell,k=sat(1-(b.y-patch.y[i])/22);
        u+=a.u[i]*k;v+=a.v[i]*k;
        charge=steam?k*sat(a.charge[i]):0;
        if(charge>.018)this.totals.fogCharge++;
        if(!steam && !ash)b.heat=Math.max(b.heat,sat(a.heat[i]*.68)*k);
        for(const c of m.twister.live.values()){
          const dx=wrap(c.x-b.x),dz=wrap(c.z-b.z),r=Math.hypot(dx,dz);
          if(r>12||c.last!==m.time||!c.clearTo(b.x,b.y,b.z))continue;
          spin=sat((12-r)*.13)*k;
          u+=spin*(dx*1.9-dz*2.7);v+=spin*(dz*1.9+dx*2.7);
          rise+=spin*12;
          if(ash)this.totals.carriedAsh++;
          if(b.heat>.11)this.totals.carriedFire++;
          break;
        }
      }
      // Eddies separate parcels vertically as the column releases
      // them. Expand into the prevailing breeze and dilute with height.
      const lobe=Math.sin(b.seed*17.37);
      const eddy=.58+Math.min(1.3,age*.46);
      u+=eddy*Math.cos(b.seed*3.77+age*.47);
      v+=eddy*Math.sin(b.seed*3.77+age*.47);
      rise+=lobe*(steam?.88:ash?1.1:.79);
      const f=1-Math.exp(-d*1.74);
      b.heat*=Math.exp(-d*.89);
      b.vx+=(u-b.vx)*f;b.vz+=(v-b.vz)*f;b.vy+=(rise-b.vy)*f;
      b.x+=b.vx*d;b.y+=b.vy*d;b.z+=b.vz*d;
      const x=eye.x+wrap(b.x-eye.x),z=eye.z+wrap(b.z-eye.z),y=b.y;
      if(this.ceiling && y>terrainHeight(this.ceiling,x,z))continue;
      const a=b.opacity*sat(age*4)*sat(1.53-1.53*age/b.life);
      const size=b.scale*(.68+Math.sqrt(age)*(ash?2.6:1.34));
      const color=steam?mist:ash?[.27,.24,.22]:[.41,.37,.33];
      if(spin>.04 && b.heat>.1){
        const power=spin*a*sat(1.7*b.heat);
        m.mark(x,y,z,size*.85,ember,power,4,b.seed-age*2,age*1.9,.74+.52*b.heat);
        m.mark(x,y,z,.13,ember,power,1,x-b.vx*.16,y-b.vy*.17,z-b.vz*.16);
      }
      if(charge>.018){
        m.mark(x,y,z,size*1.45,spark,.62*charge*a);
        m.mark(x,y,z,.11,spark,a*charge,9,x+.53*Math.sin(b.seed),y+.47,z+.6*Math.cos(45*age));
      }
      const density=(steam?.47:ash?.34:.29)/(1+age*age*(steam?.12:.18));
      m.mark(x,y,z,size,color,density*a,4,b.seed+age*.23,b.seed*2-age*.65,-1);
    }
  }

  // Spare wind slots carry the strongest low thermal intake to the
  // existing vegetation, reed and canopy shaders. Native fronts always win.
  gust(w){
    if(!this.regions.length||w!==this.world)return;
    for(const r of this.regions){
      if(!r.intake||r.wet[r.core]>.5)continue;
      const v=w.wind.uniforms.whirl.value.find(v=>!v.w);
      if(!v)break;
      v.set(r.xAt(r.core),r.y[r.core],r.zAt(r.core),r.intake);
    }
  }
  heave(x,z,r){
    if(!this.world)return;
    if(this.world.biome!=='cave' && this.films.length<6 && (this.ground(x+r+5,z).liquid ||
      this.ground(x-r-5,z).liquid || this.ground(x,z+r+5).liquid || this.ground(x,z-r-5).liquid))
      this.films.push({x,z,r:Math.min(12,r+6),start:this.world.magic.time});
    this.totals.foundations++;
    this.patch(x,z)?.deposit(x,z,Math.min(14,r+4),0,5.2,0,0,.88);
  }
  flash(arc,x,y,z){
    if(arc!==this.world?.magic?.arc)return;
    this.totals.bolt++;
    this.source(x,y,z,5.8,.52,2.2,3.45,.18);
  }
  blast(m,b){
    if(m!==this.world?.magic||!b.grounded)return;
    if(b.family===9){
      this.world.terrain.architecture?.houses?.impact('meteor',b.x,b.z);
      this.aftermath(b.x,b.y,b.z,b.water&&this.world.biome!=='cave'?'steam':'fire',1.21+.23*b.rank,9);
      this.totals.meteor++;
      this.source(b.x,b.y,b.z,6+1.3*b.rank,1.9+.54*b.rank,9+b.rank*2,0,1.88,true);
    }else if(b.family===15||b.family===16||b.family===17){
      this.totals.blast++;
      this.source(b.x,b.y,b.z,7.7,.04,12,0,.95);
    }
  }
  continuous(m){
    for(const c of m.twister.live.values()){
      if(c.last!==m.time||!Number.isFinite(c.floor))continue;
      const a=this.patch(c.x,c.z);
      if(!a)continue;
      const lava=this.world.biome==='cave'?c.wet:0;
      a.deposit(c.x,c.z,10,.084*lava,-.61,0,2.6+.84*c.tier,.045+.1*c.sand,lava?0:.106);
      const i=a.at(c.x,c.z);
      this.totals.whirl++;
      if(c.wet>.08)this.totals.wetWhirl++;
      if(a.a.heat[i]>.14)this.totals.hotWhirl++;
    }
    for(const v of m.earth?.vents??[]){
      if(m.time-v.last>.24)continue;
      const patch=this.patch(v.x,v.z);
      if(!patch)continue;
      if(v.ashAt===undefined||m.time-v.ashAt>.41){
        v.ashAt=m.time;
        const y=this.ground(v.x,v.z).height;
        this.aftermath(v.x,y+2.2,v.z,'ash',1.13,7.8);
      }
      patch.solver?.inject(wrap(v.x-patch.x),wrap(v.z-patch.z),0,.17);
      patch.deposit(v.x,v.z,6.9,.17,.21,0,0,.05);
    }
    for(const c of m.carriers.values()){
      if(c.family===20&&c.phase===2)this.patch(c.x,c.z)?.deposit(c.x,c.z,8,0,-2,0,0,.04);
    }
  }
  // Add the motion retained by the patch after the instantaneous impulse.
  // Existing ballistic trajectories, collisions and native lifting survive.
  advect(r,elapsed){
    const w=this.world,vfx=w.vfx,f=vfx.instances,v=vfx.motion,a=r.a;
    for(let j=0;j<vfx.count;j++){
      const at=j*7,i=r.at(f[at],f[at+2]);
      if(i<0)continue;
      const height=f[at+1]-r.y[i];
      if(height<-.4||height>18)continue;
      const kind=f[at+3],m=j*4;
      const drag=(kind===1?.32:kind===3?.78:1)*elapsed*sat(1-height/19);
      const hot=a.heat[i],p=a.p[i];
      const lift=(hot*2.1+a.vapor[i]*1.45-.55*Math.max(0,p));
      v[m]+=a.u[i]*drag*1.9;v[m+2]+=a.v[i]*drag*1.9;
      v[m+1]+=Math.min(6,lift)*drag;
      if((kind===1||kind===0)&&a.charge[i]>.05&&this.flecks<14){
        this.flecks++;
        w.magic.mark(f[at],f[at+1],f[at+2],.29,spark,sat(a.charge[i])*.82);
        this.totals.chargedMist++;
      }
    }
    const debris=w.terrain.architecture?.fracture;
    // Sample the same simulated air and heat that act on detached fragments.
    const houses=w.terrain.architecture?.houses;
    if(houses)for(const site of houses.active){
      const i=r.at(site.frame.cx,site.frame.cz);
      if(i>=0)houses.flow(site,a.u[i],a.v[i],a.heat[i],elapsed);
    }
    if(!debris?.count)return;
    for(const b of debris.pool){
      if(b.life<=0)continue;
      const i=r.at(b.p.x,b.p.z);
      if(i<0||Math.abs(b.p.y-r.y[i])>15)continue;
      const force=elapsed*(scale[b.material]??.3);
      b.v.x+=a.u[i]*force*2.7;b.v.z+=a.v[i]*force*2.7;
      b.v.y+=force*(a.heat[i]+a.vapor[i]+Math.max(0,-a.p[i]));
      if(Math.abs(a.u[i])+Math.abs(a.v[i])>1)this.totals.swept++;
    }
  }
  display(r,m,eye,step){
    r.scan();
    const {a,b,peak,idx,power,shock,bolt,charge}=r;
    const alpha=this.alpha,vfx=this.world.vfx;
    for(let j=0;j<r.count && this.draws<112;j++){
      const i=r.visible[j],q=a.charge[i],g=a.dust[i];
      const x=eye.x+wrap(r.xAt(i)-eye.x),z=eye.z+wrap(r.zAt(i)-eye.z);
      const y=r.y[i],u=b.u[i]+alpha*(a.u[i]-b.u[i]),v=b.v[i]+alpha*(a.v[i]-b.v[i]);
      const heat=b.heat[i]+alpha*(a.heat[i]-b.heat[i]);
      const steam=b.vapor[i]+alpha*(a.vapor[i]-b.vapor[i]);
      const t=(r.age*.64+i*.618033)%1;
      const k=.22+t*(.43+Math.min(2.4,heat+steam));
      const top=this.world.biome==='cave'?terrainHeight(this.ceiling,x,z):Infinity;
      if(y+k>top)continue;
      if(q>.047&&r.wet[i]>.5){
        m.mark(x,y+.1,z,.07,spark,.89*sat(q*2),1,x+.58*Math.sin(i),y+.12,z+.62*Math.cos(i));
        this.draws++;
      }
      if(heat>.14 && r.wet[i]<.5){
        m.mark(x,y+.18,z,1.51,ember,.18*sat(heat*.7));
        if(r.grit[i]===.25)this.totals.stone++;
        this.draws++;
      }
      if(i%3||t<.015)continue;
      const intensity=sat((steam+heat*.44+g)*.83)*Math.sin(t*Math.PI);
      const wet=steam>.083&&r.wet[i]>.09,hot=!wet&&heat>.43;
      const color=q>.09?spark:wet?mist:hot?ember:dust;
      m.mark(x+u*t*.31,y+k,z+v*t*.31,1.32+t*1.42,color,.74*intensity,4,
        i*.47,i*.87-r.age*.85,hot?.31+.41*sat(heat-1):-1);
      this.draws++;
      if(step&&((this.clock+i)%13===0)&&this.shed<4&&vfx.count<720){
        this.shed++;this.totals.shed++;
        if(wet&&r.wet[i]>.09&&(i+this.clock)%4===0){
          vfx.vent(x,y+.21,z,.49+steam*.29,true);
          this.totals.steam++;
        }
        else if(!wet&&heat>.51)vfx.emit(3,x,y+.45,z,.84);
      }
    }
    r.core=idx;
    r.intake=idx>=0?.20*sat((a.heat[idx]-.3)*.55):0;
    if(idx>=0&&peak>.11){
      const x=eye.x+wrap(r.xAt(idx)-eye.x),z=eye.z+wrap(r.zAt(idx)-eye.z);
      m.light(x,r.y[idx]+.95,z,charge>.075?spark:ember,Math.min(.95,.41*peak),5.7+peak);
      if(peak>.68&&!m.lens.w)m.refract(x,r.y[idx]+1.2,z,1.68+peak*.37);
    }
    if(step&&bolt>=0&&charge>.19&&this.clock%5===0&&r.wet[bolt]>.5){
      const x=r.xAt(bolt),z=r.zAt(bolt);
      vfx.sea.current.strike(x,z,this.clock,(u,v)=>vfx.liquidAt(this.world.planes,u,v)&&terrainHeight(this.world.planes,u,v)<.24);
    }
    if(step&&shock>=0&&power>.85&&this.clock%4===0&&r.wet[shock]>.5){
      const x=r.xAt(shock),z=r.zAt(shock);
      vfx.sea.strike(x,z,0,(u,v)=>vfx.liquidAt(this.world.planes,u,v),Math.min(.36,power*.067));
      this.totals.water++;
    }
  }
  step(m,planes,camera,elapsed){
    if(m!==this.world?.magic)return;
    const w=this.world;
    this.lastGround=planes;
    const houses=w.terrain.architecture?.houses;
    if(houses){
      // Reconcile the contact with the captured house, even if the
      // new ground was published before the burst. Deposit its air and
      // dust at the foot of the collapse, once, without moving the spell.
      for(const b of m.bursts){
        if(b.grounded||b.masonryContact||m.time-b.start>.21||
            (b.family!==9&&b.family!==17)||!houses.struck(planes,b.x,b.y,b.z))continue;
        const ground=this.ground(b.x,b.z);
        if(ground.liquid)continue;
        b.masonryContact=true;
        this.blast(m,{...b,y:ground.height,grounded:true});
      }
      for(const c of m.twister.live.values())if(c.last===m.time)houses.impact('wind',c.x,c.z);
      for(const c of m.carriers.values()){
        // A projectile can start and finish between publications when
        // cast against a wall. Only associate the local hand at point
        // blank, and only with an independently confirmed removal.
        const cause=c.family===0?'fire':c.family===9?'meteor':c.family===17?'quake':null;
        if(!cause)continue;
        if(c.phase===3){
          if(c.owner===w.frame.spellViewer&&m.time-c.since<.12)
            houses.impact(cause,w.sourceCamera.x/64,w.sourceCamera.y/64,true);
        }else if(c.phase===2)houses.impact(cause,c.x,c.z);
        else if(c.phase===1)houses.impact(cause,c.x,c.z,true);
      }
    }
    if(m.carriers.size)this.recover(m);
    if(this.traces.length)this.flare(m,camera.position);
    if(this.films.length)this.dry(m,camera.position);
    if(!this.wakes.length&&!this.regions.length&&!m.twister.live.size&&!m.earth?.vents.length&&!m.bursts.length&&!m.carriers.size){
      this.pending=0;return;
    }
    this.pending=Math.min(dt*3,this.pending+Math.max(0,elapsed));
    const wind=w.wind.sample(m.time,w.biome);
    let steps=0;
    while(this.pending>=dt){
      this.pending-=dt;this.clock++;steps++;
      this.continuous(m);
      for(let j=this.regions.length-1;j>=0;j--){
        const r=this.regions[j];
        r.surfaces(w.planes,this.ground);
        r.tick(wind.dirX*wind.speed,wind.dirZ*wind.speed);
        if(r.life<=0||r.age>.35&&r.energy<.016){
          this.free.push(r);this.regions.splice(j,1);
        }
      }
    }
    this.alpha=this.pending/dt;
    this.draws=this.shed=this.flecks=0;
    this.ceiling=w.biome==='cave'?{...planes,heights:planes.secondary}:null;
    if(this.wakes.length)this.drift(m,camera.position,wind,elapsed);
    for(const r of this.regions){
      this.advect(r,elapsed);
      this.display(r,m,camera.position,steps>0);
    }
  }
}
