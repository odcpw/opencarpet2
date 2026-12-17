// Invoked by check_campaign_parity.py. Keep the native observations in memory.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { json } from 'node:stream/consumers';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';
import { createServer } from 'vite';

const { commands, demo, full } = await json(process.stdin);
const root = process.argv[2];
const unpack = path => Uint8Array.from(gunzipSync(readFileSync(join(root, path)))).buffer;
const { packages } = JSON.parse(readFileSync(join(root, 'demo/mission.json'), 'utf8'));
assert.equal(packages.length, 5);
const vite = await createServer({
  root: fileURLToPath(new URL('../', import.meta.url)),
  configFile: false,
  server: { middlewareMode: true, hmr: false },
});

try {
  const { OriginalWasi } = await vite.ssrLoadModule('/src/original-wasi.ts');
  const { decodeRenderPublication } = await vite.ssrLoadModule('/src/render-publication.ts');
  const wasm = await WebAssembly.compile(unpack('campaign.wasm.gz'));
  const core = await OriginalWasi.open(wasm, unpack('demo/mission-files.gz'));
  const out = core.scratch(8);
  core.call('mc_game_runtime_create_v1', out);
  const handle = core.view().getBigUint64(out, true);
  const identity = () => core.json('mc_game_runtime_identity_json_v1', [handle], 65536);
  const guard = () => [handle, BigInt(identity().generation)];
  const session = () => {
    const current = identity();
    return [handle, BigInt(current.generation), BigInt(current.session.generation), BigInt(current.session.tick)];
  };
  const menu = action => core.send('mc_game_runtime_campaign_menu_command_json_v1', guard(), { action });
  core.send('mc_game_runtime_bootstrap_package_set_json_v1', guard(), {
    request_contract: 'carpet-flight-installed-package-set-bootstrap/v1', packages, defer_environment: true,
  });
  for (const command of ['cancel_loading', 'restart_new_game', 'show_new_game_map'])
    core.call('mc_game_runtime_' + command + '_v1', ...guard());

  for (const [index, mission] of demo.entries()) {
    const number = index + 1;
    core.mountEnvironment(number, unpack('demo/' + number + '/environment.gz'), number);
    menu('start_mission');
    core.call('mc_game_runtime_open_level_v1', ...guard());
    assert.equal(identity().active_runtime_flow.bound_level_id, mission.level);
    assert.equal(full[index].level, mission.level);
    assert.equal(mission.frames.length, commands.length + 1);
    for (const [tick, frame] of mission.frames.entries()) {
      if (tick) {
        const [id, , generation, turn] = session();
        core.send('mc_game_session_step_json_v1', [id, generation, turn], commands[tick - 1]);
      }
      const packet = core.read('mc_game_runtime_render_observation_copy_v1', session(), 2 * 1024 * 1024);
      const label = mission.level + ' input ' + tick;
      assert.ok(Buffer.from(frame, 'base64').equals(packet), label + ' differs from native demo');
      // The definition includes the remaining campaign graph. Compare every
      // other field, including the level package hash and terrain sequence.
      const observation = bytes => {
        const { identity: { definition_hash, ...identity }, ...rest } = decodeRenderPublication(bytes);
        return { identity, ...rest };
      };
      assert.deepEqual(observation(packet), observation(Buffer.from(full[index].frames[tick], 'base64')), label);
    }
    console.log('PASS', mission.level, mission.frames.length, 'observations against both native builds');
    if (number < demo.length) {
      core.exchange('mc_game_session_debug_command_json_v1', guard(), { operation: 'execute', line: 'win' }, 4096);
      core.call('mc_game_runtime_finish_mission_if_ready_result_v1', ...session(), core.scratch(8));
      menu('dismiss_results');
    }
  }
} finally {
  await vite.close();
}
