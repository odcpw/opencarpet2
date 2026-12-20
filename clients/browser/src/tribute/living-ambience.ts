import type { SourceCamera } from '../original-world-renderer';

type Bed = 'wind' | 'surf' | 'lava';
const rate = 24000;

/** Seeded band-limited noise. The envelope has whole cycles and the short
 * crossfade hides discontinuities in the filter state when the buffer loops. */
export function ambienceSamples(kind: Bed): Float32Array {
  const count = rate*(kind==='wind' ? 7 : 11);
  const samples=new Float32Array(count);
  let seed=kind==='wind' ? 997 : kind==='surf' ? 243 : 718;
  let slow=0, mid=0, fizz=0;
  const overlap=1200;
  for (let i=0;i<count+overlap;i++) {
    seed=(Math.imul(seed,1664525)+1013904223)>>>0;
    const noise=seed/2147483648-1;
    slow+=(noise-slow)*.026;
    mid+=(noise-mid)*.17;
    const phase=2*Math.PI*i/count;
    const swell=.69+.18*Math.sin(2*phase)+.13*Math.cos(5*phase+.6);
    if (noise>.9993) fizz=.47;
    fizz*=.996;
    const value=kind==='lava' ? 2.1*slow*swell+noise*fizz :
      kind==='surf' ? (1.38*slow+.57*mid+.043*noise)*swell*swell :
      (1.7*slow-.31*mid)*swell;
    const j=i%count;
    const fade = i<count ? 1 : 1-j/overlap;
    samples[j]=samples[j]!*(1-fade)+Math.max(-1,Math.min(1,value))*fade;
  }
  return samples;
}

/** Listener-relative energy of actual nearby liquid cells. The native
 * camera uses XY for the horizontal plane and 2048 units per turn. */
export function liquidSound(water: Uint8Array, camera: SourceCamera) {
  const x=camera.x/256, z=camera.y/256, altitude=camera.z/256;
  const angle=camera.yaw*Math.PI/1024;
  const rightX=Math.cos(angle),rightZ=Math.sin(angle);
  let sum=0, lateral=0;
  for (let j=Math.floor(z)-6;j<=Math.floor(z)+6;j++) for (let i=Math.floor(x)-6;i<=Math.floor(x)+6;i++) {
    if (!water[(i&255)+((j&255)<<8)]) continue;
    const dx=i+.5-x,dz=j+.5-z;
    const r2=dx*dx+dz*dz+altitude*altitude;
    if (r2>=36) continue;
    const weight=(1-r2/36)**2/(1+r2);
    sum+=weight;
    lateral+=weight*(dx*rightX+dz*rightZ)/Math.sqrt(.19+r2);
  }
  return {volume:sum/(sum+1.3),pan:.86*lateral/(sum+.08)};
}

interface Layer { source: AudioBufferSourceNode; gain: GainNode; stereo: StereoPannerNode }

/** Two quiet loops downstream of simulation voice admission. Both pass
 * through the game's volume, speech ducking and local recorder tap. */
export class LivingAmbience {
  private readonly buffers = new Map<Bed,AudioBuffer>();
  private layers?: {wind: Layer; liquid: Layer; kind: Bed};
  private pose?: SourceCamera;
  private last=0;

  private layer(output: GainNode, kind: Bed): Layer {
    const ctx=output.context;
    let buffer=this.buffers.get(kind);
    if (!buffer) {
      const samples=ambienceSamples(kind);
      buffer=ctx.createBuffer(1,samples.length,rate);
      buffer.getChannelData(0).set(samples);
      this.buffers.set(kind,buffer);
    }
    const source=ctx.createBufferSource(), gain=ctx.createGain(), stereo=ctx.createStereoPanner();
    source.buffer=buffer;
    source.loop=true;
    gain.gain.value=0;
    source.connect(gain);
    gain.connect(stereo);
    stereo.connect(output);
    source.start();
    return {source,gain,stereo};
  }

  update(output: GainNode, water: Uint8Array, camera: SourceCamera, cave: boolean) {
    const kind=cave ? 'lava' : 'surf';
    if (this.layers?.kind!==kind) {
      this.stop();
      this.layers={wind:this.layer(output,'wind'),liquid:this.layer(output,kind),kind};
    }
    const now=output.context.currentTime, dt=now-this.last;
    if (dt<.067 && this.pose) return;
    const {wind,liquid}=this.layers;
    const nearby=liquidSound(water,camera);
    let speed=0;
    if (this.pose && dt>0 && dt<.5) {
      const dx=((camera.x-this.pose.x+98304)%65536)-32768;
      const dz=((camera.y-this.pose.y+98304)%65536)-32768;
      const delta=Math.hypot(dx,dz,camera.z-this.pose.z);
      if (delta<2048) speed=Math.min(1,delta/(dt*3800));
    }
    this.last=now; this.pose={...camera};
    wind.gain.gain.setTargetAtTime((cave ? .18 : 1)*(.021+.105*speed),now,.24);
    wind.source.playbackRate.setTargetAtTime(.77+.53*speed,now,.29);
    liquid.gain.gain.setTargetAtTime((cave ? .109 : .125)*nearby.volume,now,.23);
    liquid.stereo.pan.setTargetAtTime(nearby.pan,now,.12);
  }

  stop() {
    if (!this.layers) return;
    for (const layer of [this.layers.wind,this.layers.liquid]) {
      layer.source.stop();
      layer.source.disconnect();
      layer.gain.disconnect();
      layer.stereo.disconnect();
    }
    this.layers=undefined;
    this.pose=undefined;
  }
}
