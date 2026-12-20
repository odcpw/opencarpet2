import assert from 'node:assert/strict';
import test from 'node:test';
import { ambienceSamples, liquidSound, LivingAmbience } from '../src/tribute/living-ambience.ts';
import { OriginalGameplayAudio } from '../src/original-audio.ts';

const pose={x:128,y:128,z:96,yaw:0,pitch:0,roll:0};
test('nearby shore pans with the listener across either seam, distant water is silent', () => {
  const water=new Uint8Array(65536);
  assert.deepEqual(liquidSound(water,pose),{volume:0,pan:0});
  water[255]=255;
  const shore=liquidSound(water,pose);
  assert.ok(shore.volume>0 && shore.pan<-.4);
  assert.ok(liquidSound(water,{...pose,yaw:1024}).pan>.4);
  assert.equal(liquidSound(water,{...pose,z:6000}).volume,0);
  water[255]=0; water[255*256]=255;
  assert.ok(liquidSound(water,{...pose,yaw:512}).pan<-.4);
});

test('wind, surf and lava have distinct, bounded waveforms and smooth loop boundaries', () => {
  const levels=new Set<number>();
  for (const kind of ['wind','surf','lava'] as const) {
    const data=ambienceSamples(kind);
    let energy=0;
    for (const v of data) {
      assert.ok(Math.abs(v)<=1); energy+=v*v;
    }
    const rms=Math.sqrt(energy/data.length);
    assert.ok(rms>.027 && rms<.21);
    assert.ok(Math.abs(data.at(-1)!-data[0]!)<.19);
    levels.add(rms);
  }
  assert.equal(levels.size,3);
});

test('ambient sources use the effects mix, retire on mute, and never take a campaign voice', () => {
  const bed=new LivingAmbience(), water=new Uint8Array(65536).fill(255);
  const targets: unknown[]=[];
  let starts=0, stops=0;
  const param=()=>({value:0,setTargetAtTime() {},cancelScheduledValues() {},setValueAtTime() {}});
  const node=()=>({connect(target: unknown) {targets.push(target);},disconnect() {}});
  const ctx={
    currentTime:1,state:'running',destination:node(),
    createGain:()=>({...node(),context:ctx,gain:param()}),
    createStereoPanner:()=>({...node(),pan:param()}),
    createBuffer:(_: number,n: number)=>({getChannelData:()=>new Float32Array(n)}),
    createBufferSource:()=>({...node(),playbackRate:param(),start(){starts++;},stop(){stops++;}}),
  };
  const player=new OriginalGameplayAudio('',()=>assert.fail(),()=>ctx as unknown as AudioContext,undefined,()=>bed.stop());
  player.activate();
  player.update([],'1',0,true,true,100);
  bed.update(player.effectsBus()!,water,pose,false);
  assert.equal(targets.filter(t=>t===player.effectsBus()).length,2);
  ctx.currentTime+=.1;
  bed.update(player.effectsBus()!,water,{...pose,x:329},false);
  assert.equal(starts,2);
  bed.update(player.effectsBus()!,water,pose,true);
  assert.equal(stops,2);
  player.update([],'1',0,false,true,100);
  assert.equal(stops,4);
  player.stop();
  assert.equal(starts,4);
  assert.equal(stops,4);
});
