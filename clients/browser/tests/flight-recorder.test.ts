import test from 'node:test';
import assert from 'node:assert/strict';
import { FlightMix, recorderFormat } from '../src/flight-recorder.ts';

test('prefer MP4 with AAC and fall back to WebM with Opus or a browser default', () => {
  assert.match(recorderFormat(() => true)!, /^video\/mp4.*mp4a/);
  assert.equal(recorderFormat(type => !type.includes('mp4a')), 'video/webm;codecs=vp8,opus');
  assert.equal(recorderFormat(() => false), undefined);
});

test('repeated clips tap a single campaign mix and leave speaker output connected', t => {
  const targets = new Set<unknown>();
  const speaker = {}, track = {}, tap = {stream: {getAudioTracks: () => [track]}};
  class Context {
    destination = speaker;
    createMediaStreamDestination() { return tap; }
    createGain() {
      return {context: this, connect: (node: unknown) => targets.add(node),
        disconnect: (node: unknown) => assert.equal(targets.delete(node), true)};
    }
  }
  const original = globalThis.AudioContext;
  t.after(() => { globalThis.AudioContext = original; });
  globalThis.AudioContext = Context as unknown as typeof AudioContext;
  const context = new AudioContext(), mix = new FlightMix();
  assert.equal(mix.output(context), mix.output(context));
  for (let clip = 0; clip < 2; clip++) {
    const tracks: unknown[] = [];
    const detach = mix.attach({addTrack: (t: unknown) => tracks.push(t)} as unknown as MediaStream);
    assert.deepEqual(tracks, [track]);
    assert.deepEqual([...targets], [speaker, tap]);
    detach();
    assert.deepEqual([...targets], [speaker]);
  }
});
