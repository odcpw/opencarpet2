// Invoked by check_campaign_parity.py. Keep the native observations in memory.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { json } from 'node:stream/consumers';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';
import { createServer } from 'vite';

const { route, earned, demo, full } = await json(process.stdin);
assert.equal(demo.length, route.length);
assert.equal(full.length, route.length);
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
  let handle = core.view().getBigUint64(out, true);
  const identity = () => core.json('mc_game_runtime_identity_json_v1', [handle], 65536);
  const guard = () => [handle, BigInt(identity().generation)];
  const session = () => {
    const current = identity();
    return [handle, BigInt(current.generation), BigInt(current.session.generation), BigInt(current.session.tick)];
  };
  const menu = action => core.send('mc_game_runtime_campaign_menu_command_json_v1', guard(), { action });
  const request = {
    request_contract: 'carpet-flight-installed-package-set-bootstrap/v1', packages, defer_environment: true,
  };
  core.send('mc_game_runtime_bootstrap_package_set_json_v1', guard(), request);
  function reload() {
    const previous = session();
    const size = core.scratch(8);
    const save = 'mc_game_runtime_save_world_json_v1';
    assert.equal(core.status(save, [...previous, 0, 0, size]), 10, 'save size query failed');
    const saved = core.read(save, previous, core.view().getUint32(size, true));
    const packages = new TextEncoder().encode(JSON.stringify(request));
    const buffer = core.scratch(packages.length + saved.length);
    core.call('mc_game_runtime_create_v1', buffer);
    const next = core.view().getBigUint64(buffer, true);
    core.bytes(buffer, packages.length).set(packages);
    core.bytes(buffer + packages.length, saved.length).set(saved);
    core.call('mc_game_runtime_load_world_with_retained_packages_json_v1',
      next, 1n, previous[0], previous[1], 1, buffer, packages.length, buffer + packages.length, saved.length);
    core.call('mc_game_runtime_destroy_v1', handle);
    handle = next;
    assert.equal(session()[3], previous[3], 'save changed the simulation tick');
  }
  for (const command of ['cancel_loading', 'restart_new_game', 'show_new_game_map'])
    core.call('mc_game_runtime_' + command + '_v1', ...guard());

  for (const [index, mission] of demo.entries()) {
    const number = index + 1;
    core.mountEnvironment(number, unpack('demo/' + number + '/environment.gz'), number);
    menu('start_mission');
    core.call('mc_game_runtime_open_level_v1', ...guard());
    assert.equal(identity().active_runtime_flow.bound_level_id, mission.level);
    assert.equal(full[index].level, mission.level);
    const { commands, reload: restoreAt } = route[index];
    for (let tick = 0; tick <= commands.length; tick++) {
      if (tick) {
        const [id, , generation, turn] = session();
        core.send('mc_game_session_step_json_v1', [id, generation, turn], commands[tick - 1]);
      }
      if (tick === restoreAt) reload();
      const frame = mission.frames[tick];
      if (!frame) continue;
      const packet = core.read('mc_game_runtime_render_observation_copy_v1', session(), 2 * 1024 * 1024);
      const label = mission.level + ' input ' + tick;
      assert.ok(Buffer.from(frame, 'base64').equals(packet), label + ' differs from native demo');
      // The definition includes the remaining campaign graph. Compare every
      // other field, including the level package hash and terrain sequence.
      const observation = bytes => {
        const { identity: { definition_hash, ...identity }, ...rest } = decodeRenderPublication(bytes);
        return { identity, ...rest };
      };
      const current = observation(packet);
      assert.deepEqual(current, observation(Buffer.from(full[index].frames[tick], 'base64')), label);
      if (!earned && tick === 0 && mission.level === 'level.magic_carpet_2.spider_cave') {
        // Both runtimes share the win command. Check the actual spellbook as well as parity.
        const learned = current.value.player_spells.filter(spell => spell.acquired);
        assert.ok(learned.some(spell => spell.id === 'spell.castle' && spell.holder_actor),
          'Win mission should carry Castle from Night Spire through to Spider Cave');
        assert.ok(!learned.some(spell => spell.id === 'spell.meteor'),
          'Win mission should not grant later pickups');
      }
    }
    if (earned || number < demo.length) {
      if (!earned) core.exchange('mc_game_session_debug_command_json_v1', guard(), { operation: 'execute', line: 'win' }, 4096);
      const args = session();
      const result = core.scratch(8);
      core.call('mc_game_runtime_finish_mission_if_ready_result_v1', ...args, result);
      assert.equal(core.view().getUint8(result), 1, 'no transition at ' + mission.level);
      const progress = identity().campaign_menu;
      assert.equal(progress.phase, 'results');
      assert.deepEqual(progress.completed_levels, demo.slice(0, number).map(m => m.level));
      if (number < demo.length) menu('dismiss_results');
    }
    console.log('PASS', mission.level, Object.keys(mission.frames).length, 'observations against both native builds');
  }
  if (!earned) {
    core.exchange('mc_game_session_debug_command_json_v1', guard(), { operation: 'execute', line: 'give all' }, 4096);
    const packet = core.read('mc_game_runtime_render_observation_copy_v1', session(), 2 * 1024 * 1024);
    const spells = decodeRenderPublication(packet).value.player_spells;
    for (const spell of spells) {
      assert.ok(spell.acquired && spell.unlocked_tier === 2, spell.id + ' should have all tiers');
      assert.ok(!spell.menu_help.castle_blocked.some(Boolean), spell.id + ' still requires a Castle');
    }
    assert.equal(spells.find(s => s.id === 'spell.meteor')?.availability, 'ready');
  }
} finally {
  await vite.close();
}
