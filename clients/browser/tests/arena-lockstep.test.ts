import { test } from 'node:test';
import { deepStrictEqual, equal, throws } from 'node:assert/strict';
import { encodeFrame, decodeFrame, encodeChat, decodeChat, LockstepCoordinator } from '../src/arena-lockstep.ts';

test('command frames use the exact little-endian 23 byte layout', () => {
  const cmd = Uint8Array.from([1,2,3,4,5,6,7,8,9,10]);
  const bytes = encodeFrame({tick: 0x12345678, slot: 3, command: cmd, digest: 0xdeadbeef});
  deepStrictEqual([...bytes], [77,67,76,49,0x78,0x56,0x34,0x12,3,1,2,3,4,5,6,7,8,9,10,0xef,0xbe,0xad,0xde]);
  deepStrictEqual(decodeFrame(bytes), {tick: 0x12345678, slot: 3, command: cmd, digest: 0xdeadbeef});
  equal(decodeFrame(bytes.subarray(1)), null);
  throws(() => encodeFrame({tick: 0, slot: 0, command: new Uint8Array(9), digest: 0}));
});
test('compact chat validates magic and UTF-8', () => {
  deepStrictEqual(decodeChat(encodeChat(2, 'Hello ✨')), {slot: 2, text: 'Hello ✨'});
  equal(decodeChat(Uint8Array.from([77,67,72,49,0,255])), null);
  throws(() => encodeChat(0, 'x'.repeat(2001)));
});
test('waits for every slot, compares prior digests and advances in slot order', () => {
  const a = new LockstepCoordinator(2, 0), b = new LockstepCoordinator(2, 1);
  const x = new Uint8Array(10).fill(1), y = new Uint8Array(10).fill(2);
  const af = a.submit(x, 123, 0), bf = b.submit(y, 123, 5);
  equal(a.advance(249), null); a.receive(bf); b.receive(af);
  deepStrictEqual(a.advance(10), [x,y]); deepStrictEqual(b.advance(10), [x,y]);
  equal(a.syncState, 'ok'); equal(a.receive(bf), false);
  a.submit(x, 10, 20); a.receive(encodeFrame({tick:1, slot:1, command:y, digest:11})); a.advance(20);
  equal(a.syncState, 'desync');
});
test('timeout repeats last command and flags uncertain synchronization', () => {
  const a = new LockstepCoordinator(2, 0); const x = new Uint8Array(10).fill(7); x.fill(0, 6);
  a.submit(new Uint8Array(10), 0, 0); a.receive(encodeFrame({tick:0,slot:1,command:x,digest:0})); a.advance(0);
  a.submit(new Uint8Array(10), 1, 100); equal(a.advance(349), null);
  deepStrictEqual(a.advance(350)?.[1], x); equal(a.syncState, 'desync');
});
test('rejects invalid slots and conflicting duplicate frames', () => {
  const a = new LockstepCoordinator(2, 0); const cmd = new Uint8Array(10);
  equal(a.receive(encodeFrame({tick:0,slot:3,command:cmd,digest:0})), false);
  a.submit(cmd, 0, 0); a.receive(encodeFrame({tick:0,slot:0,command:cmd,digest:1}));
  equal(a.syncState, 'desync');
});

test('startup readiness and one-shot relay metadata', () => {
  const a = new LockstepCoordinator(2, 0); const remote = new Uint8Array(10);
  remote.set([0x50, 2, 30, 40], 6);
  a.submit(new Uint8Array(10), 1, 0); equal(a.ready(), false);
  a.receive(encodeFrame({tick: 0, slot: 1, command: remote, digest: 1})); equal(a.ready(), true);
  deepStrictEqual(a.advance(0)?.[1], remote);
  a.submit(new Uint8Array(10), 2, 1);
  deepStrictEqual([...a.advance(251)![1]!.slice(6)], [0,0,0,0]);
});
