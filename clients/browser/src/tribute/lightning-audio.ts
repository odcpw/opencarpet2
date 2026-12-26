export type Cue='crack'|'thunder'|'hiss'|'contact';
const seconds={crack:.16,thunder:1.63,hiss:.76,contact:.29};
const spacing={crack:.17,thunder:.53,hiss:.36,contact:.19};

// A few short filtered-noise layers under the original game's samples.
// Build each waveform once. Everything goes through the existing effects bus.
function sample(ctx:BaseAudioContext,kind:Cue){
  const rate=24000;
  const buffer=ctx.createBuffer(1,Math.ceil(rate*seconds[kind]),rate);
  const out=buffer.getChannelData(0);
  let seed=1729,low=0,mid=0,bass=0;
  for(let i=0;i<out.length;i++){
    seed=(Math.imul(seed,1664525)+1013904223)>>>0;
    const n=seed/2147483648-1,t=i/rate;
    mid+=.53*(n-mid);low+=.074*(mid-low);bass+=.032*(low-bass);
    const fade=Math.min(1,t*1400,(out.length-i)/700);
    switch(kind){
      case 'crack':
        out[i]=fade*((n-low)*Math.exp(-t*111)+mid*.58*Math.exp(-t*29));
        break;
      case 'thunder':
        out[i]=fade*(bass*5+low)*(1-Math.exp(-t*42))*Math.exp(-t*2.25)*
          (.77+.23*Math.sin(32*t+Math.sin(t*14)));
        break;
      case 'contact':
        out[i]=fade*(low*1.62+.41*Math.sin(460*t+7*Math.sin(29*t)))*Math.exp(-t*19);
        break;
      case 'hiss':
        out[i]=fade*(mid-low)*(1-Math.exp(-t*89))*Math.exp(-t*5.5)*(.65+.35*Math.sin(t*113));
    }
  }
  return buffer;
}

export class LightningAudio {
  private bus:GainNode|null=null;
  private readonly samples=new Map<Cue,AudioBuffer>();
  private readonly voices=new Set<AudioBufferSourceNode>();
  private readonly last=new Map<Cue,number>();

  connect(output:GainNode|null){
    if(output===this.bus)return;
    this.stop();
    this.bus=output;
  }

  stop(){
    for(const source of this.voices){source.stop();source.disconnect();}
    this.voices.clear();
    this.last.clear();
  }

  play(kind:Cue,pan:number,volume:number,cave:boolean){
    const bus=this.bus;
    if(!bus || bus.context.state!=='running' || this.voices.size>=8)return;
    const ctx=bus.context,now=ctx.currentTime;
    if(now-(this.last.get(kind)??-1)<spacing[kind])return;
    this.last.set(kind,now);
    let clip=this.samples.get(kind);
    if(!clip){clip=sample(ctx,kind);this.samples.set(kind,clip);}
    const gain=volume*(kind==='hiss'?.21:kind==='thunder'?.24:.18);
    const emit=(delay:number,level:number,side:number)=>{
      const source=ctx.createBufferSource(),panner=ctx.createStereoPanner(),amp=ctx.createGain();
      source.buffer=clip!;
      amp.gain.value=level;
      panner.pan.value=side*.73;
      source.connect(amp).connect(panner).connect(bus);
      source.onended=()=>{
        this.voices.delete(source);
        source.disconnect();amp.disconnect();panner.disconnect();
      };
      this.voices.add(source);
      source.start(now+delay);
    };
    emit(kind==='thunder'?.085:0,gain,pan);
    if(cave && kind!=='hiss' && this.voices.size<8)emit(.146,gain*.27,-pan);
  }
}
