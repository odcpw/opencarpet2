// Small Eulerian patches in renderer units. They only read the world.
// The outer cell is an absorbing boundary. No global per-tile simulation.
import {FrankenPatch} from './franken.mjs';
const N=26, A=N*N, H=1.5, mid=N/2;
export const dt=1/30;
export const wrap=d=>d-1024*Math.round(d/1024);
const array=()=>new Float32Array(A);
const state=()=>({u:array(),v:array(),p:array(),heat:array(),vapor:array(),charge:array(),dust:array()});
const clamp=(v,m)=>Math.max(-m,Math.min(m,v));
const channels=['heat','vapor','charge','dust','u','v','p'];

// air permeability, heat loss rate, moisture available for evaporation,
// surface conductivity and erodible material. Lava never conducts as water.
const water=[1,2.6,1,1,0], lava=[1,.23,0,0,.27], grass=[.9,.69,.18,.075,.23],
  sand=[1,.77,.025,.02,1], rock=[.76,.43,.06,.055,.25], wall=[.22,.31,.015,.018,.32];

export class Region {
  constructor(slot){this.slot=slot;}
  a=state(); b=state();
  y=array(); permeability=array(); east=array(); south=array(); loss=array(); wet=array(); conductivity=array(); grit=array();
  age=0; life=0; energy=0;
  visible=new Uint16Array(A);
  rescan=true;
  at(x,z){
    const u=Math.round(wrap(x-this.x)/H)+mid, v=Math.round(wrap(z-this.z)/H)+mid;
    return u>0&&u<N-1&&v>0&&v<N-1?u+v*N:-1;
  }
  xAt(i){return this.x+(i%N-mid)*H;}
  zAt(i){return this.z+((i/N|0)-mid)*H;}
  // Prepare the fixed grids and the first solver call at attachment.
  // Keep the empty step out of live counters. start() resets both sets
  // of channels and the WASM slot before accepting a real impulse.
  prepare(api,sample){
    this.start(0,0,api,{wasmSteps:0,vortexSamples:0,wetCells:0,conductingFaces:0});
    this.surfaces(null,sample);
    this.tick(0,0);
  }
  start(x,z,api,totals){
    if(api){
      this.solver??=new FrankenPatch(api,this.slot,A,totals);
      this.solver.reset(totals);
    }else this.solver=undefined;
    this.rescan=true;
    this.x=x;this.z=z;this.age=this.life=this.energy=0;this.revision=undefined;this.ready=false;
    for(const k of channels){this.a[k].fill(0);this.b[k].fill(0);}
  }
  surfaces(revision,sample){
    if(this.revision===revision && this.ready)return;
    this.revision=revision;this.ready=true;
    for(let i=0;i<A;i++){
      const s=sample(this.xAt(i),this.zAt(i));
      const m=s.liquid?(s.cave?lava:water):s.wall?wall:s.type===3?grass:s.type===4||s.type===5?sand:rock;
      this.y[i]=s.height;this.permeability[i]=m[0];this.loss[i]=Math.exp(-dt*m[1]);this.wet[i]=m[2];
      this.conductivity[i]=m[3];this.grit[i]=m[4];
      if(i%N)this.east[i-1]=this.link(i,i-1,m[0]);
      if(i>=N)this.south[i-N]=this.link(i,i-N,m[0]);
    }
    this.solver?.surface(this);
  }
  link(i,j,permeability){
    return Math.min(permeability,this.permeability[j])
      *Math.max(0,1-.36*Math.abs(this.y[i]-this.y[j]));
  }
  deposit(x,z,radius,heat,pressure,charge,spin,dust,moisture=0){
    this.rescan=true;
    this.life=Math.max(this.life,heat>0?5:spin?1.6:2.4);
    if(spin)this.solver?.inject(wrap(x-this.x),wrap(z-this.z),spin,0);
    const a=this.a, r2=radius*radius;
    for(let j=1;j<N-1;j++){
      const dz=wrap(this.z+(j-mid)*H-z);
      if(dz*dz>r2)continue;
      for(let i=1;i<N-1;i++){
        const dx=wrap(this.x+(i-mid)*H-x),d2=dx*dx+dz*dz;
        if(d2>=r2)continue;
        const k=i+j*N,g=(1-d2/r2)**2;
        a.heat[k]=Math.min(4,a.heat[k]+heat*g);
        a.p[k]=clamp(a.p[k]+pressure*g,15);
        a.charge[k]=Math.min(3,a.charge[k]+charge*g*this.conductivity[k]);
        a.dust[k]=Math.min(2,a.dust[k]+dust*g*this.grit[k]);
        a.vapor[k]=Math.min(2,a.vapor[k]+moisture*g*this.wet[k]);
        const wind=(spin*g)/Math.sqrt(d2+.65);
        a.u[k]=clamp(a.u[k]+((this.solver?0:dz)-.42*dx)*wind,16);
        a.v[k]=clamp(a.v[k]-((this.solver?0:dx)+.42*dz)*wind,16);
      }
    }
  }
  tick(wx,wz){
    const a=this.a,b=this.b,{east:E,south:S}=this;
    this.age+=dt;this.life-=dt;
    const fs=this.solver;
    fs?.step(a,wx,wz);
    let energy=0;
    for(let j=1;j<N-1;j++)for(let i=1;i<N-1;i++){
      const k=i+N*j,l=k-1,r=k+1,t=k-N,d=k+N;
      const e=E[k],w=E[l],s=S[k],n=S[t],p=a.p[k];
      // Pressure gradient drives velocity. Flux is shared across edges,
      // including partial transmission over shallow slopes.
      // VPM supplies a velocity field. Relax toward it with the same
      // damping as the original rotational impulse. Keep pressure and
      // the radial intake common to both backends.
      const driftX=fs?.u[k]??0, driftZ=fs?.v[k]??0;
      const curl=clamp((a.v[r]-a.v[l]-a.u[d]+a.u[t])*.046,.41);
      b.u[k]=clamp(.09*driftX+.91*a.u[k]-.24*((a.p[r]-p)*e+(p-a.p[l])*w)+curl*a.v[k]*.2,16);
      b.v[k]=clamp(.09*driftZ+.91*a.v[k]-.24*((a.p[d]-p)*s+(p-a.p[t])*n)-curl*a.u[k]*.2,16);
    }
    // Use the new velocities for divergence. Advancing both fields
    // explicitly would amplify waves after rapid Fireball II impacts.
    for(let j=1;j<N-1;j++)for(let i=1;i<N-1;i++){
      const k=i+N*j,l=k-1,r=k+1,t=k-N,d=k+N;
      const e=E[k],w=E[l],s=S[k],n=S[t],p=a.p[k],u=b.u[k],v=b.v[k];
      const div=(b.u[r]+b.u[k])*e-(b.u[l]+b.u[k])*w+(b.v[d]+b.v[k])*s-(b.v[t]+b.v[k])*n;
      const h=a.heat[k],q=a.charge[k],m=a.vapor[k],c=this.conductivity[k];
      b.p[k]=clamp(.84*p-.23*div+.035*((a.p[l]-p)*w+(a.p[r]-p)*e+(a.p[t]-p)*n+(a.p[d]-p)*s)+.027*h,14);
      // First-order upwind transport. Limit the sum of the Courant
      // numbers so a source stays bounded during violent gusts.
      const x=u+wx,z=v+wz;
      const ax=Math.min(.395,Math.abs(x)*dt/H)*(x>0?w:e);
      const az=Math.min(.395,Math.abs(z)*dt/H)*(z>0?n:s);
      const ix=x>0?l:r,iz=z>0?t:d;
      const evap=fs?fs.evaporation[k]:h*this.wet[k]*.065;
      const mobile=.12+.27*this.wet[k];
      b.heat[k]=Math.max(0,this.loss[k]*(h+mobile*(ax*(a.heat[ix]-h)+az*(a.heat[iz]-h))
        +(fs?fs.conduction[k]:.033*((a.heat[r]-h)*e+(a.heat[l]-h)*w+(a.heat[d]-h)*s+(a.heat[t]-h)*n)))-evap);
      b.vapor[k]=Math.min(3,.968*(m+ax*(a.vapor[ix]-m)+az*(a.vapor[iz]-m))+evap*2.8);
      const g=a.dust[k];
      b.dust[k]=.969*(g+ax*(a.dust[ix]-g)+az*(a.dust[iz]-g))+.002*this.grit[k]*Math.abs(p);
      b.charge[k]=.86*(q+.218*c*((a.charge[l]-q)*this.conductivity[l]*w+
        (a.charge[r]-q)*this.conductivity[r]*e+(a.charge[t]-q)*this.conductivity[t]*n+
        (a.charge[d]-q)*this.conductivity[d]*s));
      energy=Math.max(energy,h,m,q,g,Math.abs(p),Math.abs(u)*.1,Math.abs(v)*.1);
    }
    this.rescan=true;
    this.a=b;this.b=a;this.energy=energy;
  }
  // Peaks and qualifying cells depend only on the current solver state.
  // Preserve ascending order for the shared mark and emission budgets.
  // Eye position, interpolation and terrain contacts still run every frame.
  scan(){
    if(!this.rescan)return;
    const a=this.a;
    let peak=0,idx=-1,power=0,shock=-1,bolt=-1,charge=0,count=0;
    for(let i=0;i<A;i++){
      const h=a.heat[i],s=a.vapor[i],q=a.charge[i],g=a.dust[i];
      const glow=h*.82+s*.6+q;
      if(glow>peak){peak=glow;idx=i;}
      if(q>charge){charge=q;bolt=i;}
      if(a.p[i]>power){power=a.p[i];shock=i;}
      if(h+s+g+q>=.073)this.visible[count++]=i;
    }
    this.peak=peak;this.idx=idx;this.power=power;this.shock=shock;
    this.bolt=bolt;this.charge=charge;this.count=count;this.rescan=false;
  }
}
