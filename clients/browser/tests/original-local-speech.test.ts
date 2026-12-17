import assert from 'node:assert/strict';
import { test } from 'node:test';

import { LocalSpeech } from '../src/original-local-speech.ts';
import type { OriginalWasi } from '../src/original-wasi.ts';
import { ownerSpeech, speechWave } from '../src/owner-speech.ts';

test('native objective lines survive dropped frames, but not a new mission or an acknowledgement', () => {
  const memory = new ArrayBuffer(20000), view = new DataView(memory);
  const u32 = (offset: number, value: number) => view.setUint32(offset, value, true);
  const u64 = (offset: number, value: bigint) => view.setBigUint64(offset, value, true);
  let head = 0n, pages = 0;
  const core = {
    has: () => true, scratch: () => 8, view: () => view,
    bytes: (at: number, size: number) => new Uint8Array(memory, at, size),
    call(name: string, handle: bigint, query: number, rows: number, capacity: number, stride: number, batch: number) {
      assert.equal(name, 'mc_native_campaign_presentation_events_copy_since_v1');
      assert.equal(handle, 9n);
      assert.equal(view.getUint32(query, true), 2);
      assert.equal(view.getUint32(query + 4, true), 40);
      const generation = view.getBigUint64(query + 8, true), cursor = view.getBigUint64(query + 16, true);
      const count = Math.min(capacity, Number(head - cursor)), next = cursor + BigInt(count);
      pages++;
      u32(batch, 2); u32(batch + 4, 56); u64(batch + 8, generation);
      u64(batch + 16, next); u64(batch + 24, head); u32(batch + 32, count);
      view.setUint8(batch + 36, Number(next < head));
      for (let i = 0; i < count; i++) {
        const at = rows + i * stride, id = cursor + BigInt(i + 1);
        u32(at, 2); u32(at + 4, 72); u64(at + 8, generation); u64(at + 16, id);
        u32(at + 32, id % 2n === 0n ? 0x104 : 0x101);
        u32(at + 36, (4 << 16) | (2 << 8) | 2); u32(at + 44, 123); u32(at + 48, 345);
      }
    },
  };
  const reader = new LocalSpeech(core as unknown as OriginalWasi);
  const read = (generation = 7n) => reader.events(9n, generation, head);
  assert.deepEqual(read(), []);
  head = 259n;
  const cue = [{ generation: '7', sequence: '258', track: 2, segment: 4, duck: true, start_ms: 123, length_ms: 345 }];
  assert.deepEqual(read(), cue);
  reader.complete('6', '258');
  reader.complete('7', '256');
  assert.deepEqual(read(), cue);
  assert.equal(pages, 2);
  reader.complete('7', '258');
  assert.deepEqual(read(), []);
  head++;
  assert.equal(read().length, 1);
  assert.deepEqual(read(8n), []);
});

test('disc speech reads only the native CD range and rejects incomplete track lists', async () => {
  const indexes = Array.from({length: 28}, (_, i) => '  INDEX 01 00:00:' + String(i).padStart(2, '0'));
  const cfg = new File([indexes.join('\r\n')], 'MC2.cfg');
  const bytes = new Uint8Array(28 * 2352);
  bytes.fill(37, 6 * 2352, 7 * 2352);
  const disc = new File([bytes], 'MC2.dat');
  assert.equal(await ownerSpeech([disc], disc), undefined);
  assert.equal(await ownerSpeech([new File([indexes.slice(1).join('\n')], 'MC2.cfg')], disc), undefined);
  const tracks = await ownerSpeech([disc, cfg], disc);
  assert.equal(tracks?.length, 27);
  const cue = {track: 6, segment: 1, start_ms: 999, length_ms: 10};
  const wave = new Uint8Array(await speechWave(tracks!, cue).arrayBuffer());
  assert.equal(wave.length, 44 + 441 * 4);
  assert.equal(new TextDecoder().decode(wave.subarray(8, 12)), 'WAVE');
  assert.ok(wave.subarray(44).every(n => n === 37));
  assert.throws(() => speechWave(tracks!, {...cue, length_ms: 15}), /range/);
});
