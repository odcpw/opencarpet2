// One looping wind bed with continuously mixed spray and grit. The
// original flight audio owns mute, volume, recording and voice timing.
export class WhirlwindAudio {
  private bus:GainNode|null=null;
  private buffer?:AudioBuffer;
  private voice?:AudioBufferSourceNode;
  private gains:GainNode[]=[];
  private pan?:StereoPannerNode;
  private nodes:AudioNode[]=[];
  private next=0;

  connect(output:GainNode|null){
    if(this.bus===output)return;
    this.stop();
    this.bus=output;
    // Generate the immutable samples when the bus becomes available.
    // Voice creation and playback still wait for an audible cast.
    if(output&&!this.buffer)this.buffer=this.noise(output.context);
  }
  stop(){
    this.voice?.stop();this.voice=undefined;
    for(const node of this.nodes)node.disconnect();
    this.nodes.length=this.gains.length=0;
    this.next=0;
  }
  private noise(ctx:BaseAudioContext){
    const buffer=ctx.createBuffer(1,48000,16000);
    const data=buffer.getChannelData(0);
    let seed=511,bass=0;
    for(let i=0;i<data.length;i++){
      seed=(Math.imul(seed,1664525)+1013904223)>>>0;
      const n=seed/2147483648-1;
      bass+=.085*(n-bass);
      data[i]=(.48*n+1.2*bass)*(.76+.2*Math.sin(i*Math.PI/1200)+.04*Math.cos(i*Math.PI/240));
    }
    return buffer;
  }
  private start(bus:GainNode,cave:boolean){
    const ctx=bus.context,src=ctx.createBufferSource();
    this.voice=src;src.loop=true;src.buffer=this.buffer!;
    const pan=this.pan=ctx.createStereoPanner();
    pan.connect(bus);this.nodes.push(src,pan);
    if(cave){
      const echo=ctx.createDelay(),g=ctx.createGain();
      echo.delayTime.value=.135;g.gain.value=.29;
      pan.connect(echo).connect(g).connect(bus);
      this.nodes.push(echo,g);
    }
    for(const hz of [137,1620,540]){
      const filter=ctx.createBiquadFilter(),amp=ctx.createGain();
      filter.type='bandpass';filter.frequency.value=hz;filter.Q.value=.65;
      amp.gain.value=0;
      src.connect(filter).connect(amp).connect(pan);
      this.gains.push(amp);this.nodes.push(amp,filter);
    }
    src.start();
  }
  mix(volume:number,side:number,wet:number,grit:number,time:number,cave:boolean){
    const bus=this.bus;
    if(!bus||!volume||bus.context.state!=='running'){
      if(this.voice)this.stop();
      return;
    }
    const now=bus.context.currentTime;
    if(now<this.next)return;
    if(!this.voice)this.start(bus,cave);
    this.next=now+.026;
    this.voice!.playbackRate.setTargetAtTime(.82+.13*Math.sin(time*7)+.34*volume,now,.045);
    this.pan!.pan.setTargetAtTime(Math.max(-1,Math.min(1,side+.13*Math.cos(time*8))),now,.048);
    this.gains[0]!.gain.setTargetAtTime(volume*.77,now,.055);
    this.gains[1]!.gain.setTargetAtTime(volume*(.061+wet*.24),now,.04);
    this.gains[2]!.gain.setTargetAtTime(volume*(.12+grit*.31*Math.pow(Math.abs(Math.sin(time*29)),9)),now,.018);
  }
}
