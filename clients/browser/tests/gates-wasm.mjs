// No state edits or skipped ticks. Pilot the same command interface as the browser.
import { readFile } from 'node:fs/promises';
import assert from 'node:assert/strict';
import { ArenaWasm } from '../src/arena-wasm.ts';
import { routes } from '../src/gates.ts';
const wasm = await readFile(
  new URL('../../../target/wasm32-unknown-unknown/release/sim_arena_wasm.wasm', import.meta.url),
);
const url = 'data:application/wasm;base64,' + wasm.toString('base64');
const wrap = (v) => ((v + 384) % 256) - 128;
for (const [i, route] of routes.entries()) {
  const arena = await ArenaWasm.load(
    {
      voyage: i + 1,
      biome: route.biome,
      humans: 1,
      rivals: 1,
      coop: true,
      wingmen: 0,
      tier: 0,
      seed: BigInt(i + 1),
    },
    url,
  );
  try {
    let s = arena.snapshot(0),
      last = s.wizards[0];
    while (!s.done) {
      const me = s.wizards[0],
        v = s.voyage;
      const cmd = new Uint8Array(10);
      if (v.tower < v.required) {
        if (me.selected_spell !== 6) {
          cmd[0] = 40;
          cmd[1] = 6;
        } else cmd[5] = 16;
      } else if (v.guardians) {
        if (me.selected_spell !== 0) {
          cmd[0] = 40;
          cmd[1] = 0;
        } else cmd[5] = 16;
      } else {
        const dx = wrap(v.x - me.x),
          dy = wrap(v.y - me.y);
        const angle = Math.atan2(dy, dx) - me.yaw;
        const turn = Math.atan2(Math.sin(angle), Math.cos(angle));
        const speed = Math.hypot(me.x - last.x, me.y - last.y);
        const target = Math.abs(turn) > 0.33 ? 0.16 : 1.37;
        cmd[3] = Math.min(127, Math.max(-127, Math.round(turn * 190 - me.roll * 110)));
        cmd[4] = Math.round(Math.max(-100, Math.min(100, (v.z - me.z) * 21 - me.pitch * 70)));
        cmd[5] =
          (speed < target - 0.07 ? 1 : speed > target + 0.12 ? 2 : 0) |
          (me.life < 65 && me.shield === 0 ? 32 : 0);
      }
      arena.setCommand(0, cmd);
      const digest = arena.step();
      last = me;
      s = arena.snapshot(0);
      assert.equal(s.digest, digest);
    }
    console.log(
      route.name,
      s.voyage.victor,
      s.tick,
      s.voyage.reached,
      s.voyage.mana,
      s.voyage.tower,
      s.wizards[0].life,
    );
    assert.equal(s.voyage.victor, 0, route.name);
  } finally {
    arena.destroy();
  }
}
