// The solver owns only the three surface grids. Gameplay runs in a separate instance.
export async function openSolver(){
  if(typeof __ELEMENTS__==="undefined")return;
  const url=new URL(__ELEMENTS__,document.baseURI);
  const {create}=await import(/* @vite-ignore */ url.href);
  const exports=await create();
  if(typeof exports.step!=="function"||typeof exports.reset!=="function"||typeof exports.inject!=="function")
    throw Error("Unexpected FrankenSim bridge");
  return exports;
}

export class FrankenPatch{
  constructor(api,slot,area,totals){
    this.api=api;this.slot=slot;this.area=area;this.totals=totals;
  }
  reset(totals){
    this.totals=totals;
    this.offset=this.api.reset(this.slot);
    this.refresh();
  }
  refresh(){
    const memory=this.api.memory.buffer;
    if(this.memory===memory)return;
    this.memory=memory;
    const grid=i=>new Float32Array(memory,this.offset+i*this.area*4,this.area);
    this.heat=grid(0);this.wet=grid(1);this.east=grid(2);this.south=grid(3);
    this.u=grid(4);this.v=grid(5);this.conduction=grid(6);this.evaporation=grid(7);
  }
  surface(r){
    this.refresh();
    this.wet.set(r.wet);this.east.set(r.east);this.south.set(r.south);
  }
  inject(x,z,spin,fire){
    this.api.inject(this.slot,x,z,spin,fire);
    if(spin)this.totals.funnelInputs++;
    if(fire)this.totals.fireInputs++;
  }
  step(a,wx,wz){
    this.refresh();
    this.heat.set(a.heat);
    const result=this.api.step(this.slot,wx,wz)>>>0;
    if(result===0xffffffff)throw Error('FrankenSim rejected the surface state');
    this.refresh();
    this.totals.wasmSteps++;
    this.totals.vortexSamples+=result&63;
    this.totals.wetCells+=(result>>>6)&1023;
    this.totals.conductingFaces+=result>>>16;
  }
}
