use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::json;
use sim_arena_wasm::{
    ArenaSession, arena_alloc, arena_free, arena_load_policy, arena_set_human_cmd,
};
use sim_env::{ArenaConfig, FactoredAction, SkirmishArena};
use sim_input::PlayerCommand;

const DUELIST: &[u8] = include_bytes!("../../../mods/neural-wizards/duelist.carpetai");
const CASTLE_RUSHER: &[u8] = include_bytes!("../../../mods/neural-wizards/castle_rusher.carpetai");
const WINGMAN: &[u8] = include_bytes!("../../../mods/neural-wizards/coop_wingman.carpetai");
const SEED: u64 = 0x1020_3040_5060_7080;

#[test]
fn two_sessions_lockstep_for_120_ticks() {
    let mut sessions = [
        ArenaSession::new(SEED, 1, 2, 2, 2, 3, 3).unwrap(),
        ArenaSession::new(SEED, 1, 2, 2, 2, 3, 3).unwrap(),
    ];
    for session in &mut sessions {
        assert!(session.load_policy(0, DUELIST));
        assert!(session.set_smart_ping(1, 128.25, 80.5));
        assert!(session.load_policy(2, WINGMAN));
    }

    let mut previous = None;
    for tick in 0..120 {
        let digests = sessions.each_mut().map(|session| {
            if tick % 24 == 0 {
                assert!(session.set_smart_ping((tick / 24 + 1) % 5, 120.5, 84.0));
            }
            if tick == 65 {
                assert!(session.load_policy(1, CASTLE_RUSHER));
            }
            for slot in 0..2 {
                let command = PlayerCommand {
                    roll: if (tick / 20 + slot) % 2 == 0 { 31 } else { -31 },
                    pitch: if tick % 24 < 12 { 30 } else { -30 },
                    flags: if tick % 12 < 6 { 0x11 } else { 0x02 },
                    ..PlayerCommand::default()
                };
                assert!(session.set_human_cmd(slot, command));
            }
            session.step()
        });
        assert_eq!(digests[0], digests[1], "tick {tick}");
        assert_ne!(Some(digests[0]), previous, "arena stopped at tick {tick}");
        previous = Some(digests[0]);
    }
}

#[test]
fn policy_and_commands_respect_slots_and_buffers() {
    use sim_arena_wasm::{
        arena_create, arena_destroy, arena_set_smart_ping, arena_snapshot_json, arena_step,
        arena_terrain_copy, arena_terrain_len,
    };

    let session = arena_create(7, 23, 1, 1, 1, 1, 0, 2);
    assert_ne!(session, 0);
    assert!(arena_alloc(0).is_null());
    let command = arena_alloc(10);
    assert!(!command.is_null());
    assert_eq!(arena_set_human_cmd(session, 0, command), 0);
    assert_eq!(arena_set_human_cmd(session, 1, command), -1);
    assert_eq!(arena_set_human_cmd(session, 0, command.wrapping_add(1)), -1);
    assert_eq!(arena_set_human_cmd(session, 0, std::ptr::null()), -1);
    assert!(arena_load_policy(session, 2, command, 10) < 0);
    assert!(arena_load_policy(session, 2, command, usize::MAX) < 0);
    assert_eq!(arena_terrain_len(session), 8196);
    assert_eq!(arena_terrain_copy(session, command, 10), 0);
    assert_eq!(arena_terrain_copy(session, command, 8196), 0);
    assert_eq!(arena_snapshot_json(session, 3, std::ptr::null_mut(), 0), 0);
    let required = arena_snapshot_json(session, 0, std::ptr::null_mut(), 0);
    assert!(required > 10);
    assert_eq!(arena_snapshot_json(session, 0, command, 10), required);
    assert_eq!(arena_snapshot_json(session, 0, command, required), 0);
    assert_eq!(arena_set_smart_ping(session, 2, 128.25, 80.5), 0);
    assert_eq!(arena_set_smart_ping(session, 5, 128.25, 80.5), -1);
    assert_eq!(arena_set_smart_ping(session, 2, f32::NAN, 80.5), -1);
    arena_free(command, 9);
    assert_eq!(arena_set_human_cmd(session, 0, command), 0);
    arena_free(command, 10);
    assert_eq!(arena_set_human_cmd(session, 0, command), -1);
    assert_ne!(arena_step(session), 0);
    arena_destroy(session);
    assert_eq!(arena_step(session), 0);
    assert_eq!(arena_terrain_len(session), 0);
    assert_eq!(arena_snapshot_json(session, 0, std::ptr::null_mut(), 0), 0);
    arena_destroy(session);
}

#[test]
fn solo_and_multiplayer_rosters_preserve_team_slots() {
    for rivals in 1..=3 {
        for wingmen in 0..=3 {
            let session = ArenaSession::new(SEED, 1, 1, wingmen, rivals, 2, 0).unwrap();
            let teams: Vec<_> = session
                .arena()
                .wizard_snapshots()
                .map(|row| row.team)
                .collect();
            assert_eq!(
                teams,
                [vec![0; 1 + wingmen as usize], vec![1; rivals as usize]].concat()
            );
        }
        assert!(ArenaSession::new(SEED, 0, 1, 0, rivals, 0, 0).is_some());
    }
    for humans in 2..=4 {
        for mode in 0..=1 {
            let session = ArenaSession::new(SEED, mode, humans, 0, 0, 2, 0).unwrap();
            let teams: Vec<_> = session
                .arena()
                .wizard_snapshots()
                .map(|row| row.team)
                .collect();
            let expected: Vec<_> = (0..humans)
                .map(|slot| {
                    if mode == 0 {
                        u8::try_from(slot).unwrap()
                    } else {
                        0
                    }
                })
                .collect();
            assert_eq!(teams, expected);
        }
    }
    assert!(ArenaSession::new(SEED, 1, 4, 3, 1, 2, 0).is_some());
    assert!(ArenaSession::new(SEED, 1, 4, 3, 2, 2, 0).is_none());
    assert!(ArenaSession::new(SEED, 0, 0, 0, 2, 2, 0).is_none());
}

#[test]
fn god_command_refills_solo_mana_and_is_rejected_in_multiplayer() {
    let mut solo = ArenaSession::new(SEED, 0, 1, 0, 1, 0, 0).unwrap();
    let mut multiplayer = ArenaSession::new(SEED, 0, 2, 0, 0, 0, 0).unwrap();
    let command = PlayerCommand {
        opcode: 41,
        argument_1: 1,
        flags: 16,
        ..PlayerCommand::default()
    };
    assert!(!multiplayer.set_human_cmd(0, command));
    assert!(solo.set_human_cmd(0, command));
    solo.step();
    let wizard = solo.arena().wizard_snapshots().next().unwrap();
    assert_eq!(wizard.mana, wizard.max_mana);
    assert_eq!(wizard.life, wizard.max_life);
    assert_eq!(solo.arena().projectile_snapshots().count(), 1);
}

#[test]
fn human_input_matches_masked_arena_actions() {
    let mut session = ArenaSession::new(SEED, 0, 2, u32::MAX, 0, 0, 0).unwrap();
    let mut arena = SkirmishArena::new(
        ArenaConfig {
            frame_skip: 1,
            ..ArenaConfig::default()
        },
        SEED,
    )
    .unwrap();
    let action = FactoredAction {
        longitudinal: 1,
        lateral: 2,
        roll_bin: 5,
        pitch_bin: 2,
        cast_left: 1,
        cast_right: 1,
        // This spell slot is reserved by the action schema and masked by the arena.
        spell_op: 26,
    };
    let command = PlayerCommand {
        roll: 29,
        pitch: -72,
        ..action.to_player_command()
    };
    assert!(session.set_human_cmd(0, command));
    for _ in 0..8 {
        arena.step(&[action, FactoredAction::default()]).unwrap();
        let [a, b, c, d, ..] = arena.state_digest().to_le_bytes();
        assert_eq!(session.step(), u32::from_le_bytes([a, b, c, d]));
    }
}

#[test]
#[ignore = "requires Node.js and the release wasm32-unknown-unknown build"]
fn node_instantiates_and_steps_real_wingmen() {
    let mut native = ArenaSession::new(SEED, 1, 2, 1, 1, 2, 3).unwrap();
    for (personality, checkpoint) in (0..).zip([DUELIST, CASTLE_RUSHER, WINGMAN]) {
        assert!(native.load_policy(personality, checkpoint));
    }
    let terrain = native.arena().terrain_snapshot();
    let initial = native.snapshot_json(1).unwrap();
    assert!(native.set_smart_ping(3, 120.0, 84.0));
    let mut frames = Vec::new();
    for tick in 0..30 {
        let commands = [
            if tick == 0 {
                PlayerCommand {
                    opcode: 40,
                    argument_1: 6,
                    ..PlayerCommand::default()
                }
            } else {
                PlayerCommand {
                    flags: if tick == 1 { 16 } else { 0 },
                    ..PlayerCommand::default()
                }
            },
            PlayerCommand {
                roll: 32,
                pitch: 16,
                flags: 17,
                ..PlayerCommand::default()
            },
        ];
        for (slot, command) in (0..).zip(commands) {
            assert!(native.set_human_cmd(slot, command));
        }
        native.step();
        let snapshot = native.snapshot_json(1).unwrap();
        frames.push(
            json!({ "commands": commands.map(PlayerCommand::to_bytes), "snapshot": snapshot }),
        );
    }

    let mut custom = ArenaSession::new(SEED, 1, 2, 1, 1, 2, 3).unwrap();
    let heights: Vec<u8> = (0..65_536).map(|i| (i >> 5) as u8).collect();
    let hazards: Vec<u8> = (0..65_536).map(|i| u8::from(i % 7 == 0)).collect();
    assert!(custom.set_custom_terrain(&heights, &hazards));
    let custom_initial = custom.snapshot_json(1).unwrap();
    let custom_digests: Vec<u32> = (0..30).map(|_| custom.step()).collect();

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut child = Command::new("node")
        .args(["-e", NODE_SMOKE])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start Node.js");
    let mut stdin = child.stdin.take().unwrap();
    serde_json::to_writer(&mut stdin, &json!({
        "customInitial": custom_initial, "customDigests": custom_digests,
        "heights": terrain.heights, "hazards": terrain.hazards, "initial": initial, "frames": frames,
    })).unwrap();
    stdin.flush().unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "Node.js exited with {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}

const NODE_SMOKE: &str = r"
const assert = require('node:assert/strict');
const fs = require('node:fs');

async function run() {
    const expected = JSON.parse(fs.readFileSync(0, 'utf8'));
    const wasm = fs.readFileSync('target/wasm32-unknown-unknown/release/sim_arena_wasm.wasm');
    const { module, instance } = await WebAssembly.instantiate(wasm, {});
    const imports = WebAssembly.Module.imports(module);
    assert.equal(imports.length, 0);
    const names = WebAssembly.Module.exports(module).filter(item => item.kind === 'function').map(item => item.name).sort();
    assert.deepEqual(names, [
        'arena_alloc', 'arena_cave_clearance', 'arena_create', 'arena_destroy', 'arena_free',
        'arena_height_samples_per_unit', 'arena_load_policy', 'arena_load_terrain',
        'arena_set_human_cmd', 'arena_set_smart_ping', 'arena_snapshot_json', 'arena_step',
        'arena_terrain_copy', 'arena_terrain_len',
    ]);
    const exports = instance.exports;
    const bytes = (ptr, len) => new Uint8Array(exports.memory.buffer, ptr, len);
    const create = () => exports.arena_create(0x50607080, 0x10203040, 1, 2, 1, 1, 2, 3);
    const arena = create();
    const scripted = create();
    assert.ok(arena && scripted && arena !== scripted);
    const custom = create();
    const cells = 256 * 256;
    const planes = exports.arena_alloc(2 * cells);
    const data = bytes(planes, 2 * cells);
    for (let i = 0; i < cells; i++) { data[i] = i >> 5; data[cells+i] = Number(i % 7 === 0); }
    assert.equal(exports.arena_load_terrain(custom, planes, 2*cells-1), -1);
    assert.equal(exports.arena_load_terrain(custom, planes, 2*cells), 0);
    const jsonLen = exports.arena_snapshot_json(custom, 1, planes, 2*cells);
    assert.deepEqual(JSON.parse(new TextDecoder().decode(bytes(planes,jsonLen))), JSON.parse(expected.customInitial));
    for (const digest of expected.customDigests) assert.equal(exports.arena_step(custom) >>> 0, digest);
    assert.equal(exports.arena_load_terrain(custom, planes, 2*cells), -1);
    exports.arena_free(planes, 2*cells);
    exports.arena_destroy(custom);

    const policies = ['duelist', 'castle_rusher', 'coop_wingman'];
    for (const [personality, name] of policies.entries()) {
        const checkpoint = fs.readFileSync('mods/neural-wizards/' + name + '.carpetai');
        const ptr = exports.arena_alloc(checkpoint.length);
        assert.ok(ptr);
        bytes(ptr, checkpoint.length).set(checkpoint);
        assert.equal(exports.arena_load_policy(arena, personality, ptr, checkpoint.length), 0);
        exports.arena_free(ptr, checkpoint.length);
    }

    const terrainLen = exports.arena_terrain_len(arena);
    assert.equal(terrainLen, 8196);
    const terrainPtr = exports.arena_alloc(terrainLen);
    assert.ok(terrainPtr);
    assert.equal(exports.arena_terrain_copy(arena, terrainPtr, terrainLen - 1), 0);
    assert.equal(exports.arena_terrain_copy(arena, terrainPtr, terrainLen), terrainLen);
    const terrain = bytes(terrainPtr, terrainLen);
    const gridSize = new DataView(terrain.buffer, terrain.byteOffset, terrain.byteLength).getUint16(0, true);
    assert.equal(gridSize, 64);
    assert.deepEqual([...terrain.subarray(2, 4)], [2, 0]);
    assert.deepEqual([...terrain.subarray(4, 4100)], expected.heights);
    assert.deepEqual([...terrain.subarray(4100)], expected.hazards);
    const lavaTiles = expected.hazards.filter(hazard => hazard === 2).length;
    assert.ok(lavaTiles > 0 && lavaTiles < 4096);
    assert.ok(Math.max(...expected.heights) >= 20);
    exports.arena_free(terrainPtr, terrainLen);

    const cap = 16 * 1024;
    const ptr = exports.arena_alloc(cap);
    assert.ok(ptr);
    const decoder = new TextDecoder('utf-8', { fatal: true });
    function snapshot(viewer) {
        const len = exports.arena_snapshot_json(arena, viewer, ptr, cap);
        assert.ok(len > 0 && len <= cap);
        return JSON.parse(decoder.decode(bytes(ptr, len)));
    }
    const required = exports.arena_snapshot_json(arena, 1, 0, 0);
    assert.ok(required > 1 && required <= cap);
    bytes(ptr, cap).fill(0x5a);
    assert.equal(exports.arena_snapshot_json(arena, 1, ptr, required - 1), required);
    assert.ok(bytes(ptr, cap).every(byte => byte === 0x5a));
    assert.equal(exports.arena_snapshot_json(arena, 4, ptr, cap), 0);
    const initial = JSON.parse(expected.initial);
    assert.deepEqual(snapshot(1), initial);
    assert.deepEqual(snapshot(0), { ...initial, viewer_slot: 0 });

    for (const handle of [arena, scripted]) {
        assert.equal(exports.arena_set_smart_ping(handle, 3, 120, 84), 0);
    }
    let state;
    let differed = false;
    let shotsSeen = 0;
    const fields = {
        wizards: 'slot team alive x y z yaw pitch roll life max_life mana max_mana shield selected_spell score',
        castles: 'slot team x y z stage life mana',
        spheres: 'x y z mana owner',
        creatures: 'kind x y z life max_life',
        projectiles: 'spell owner x y z',
    };
    for (const [tick, frame] of expected.frames.entries()) {
        for (const [slot, command] of frame.commands.entries()) {
            bytes(ptr, 10).set(command);
            for (const handle of [arena, scripted]) {
                assert.equal(exports.arena_set_human_cmd(handle, slot, ptr), 0);
            }
        }
        const digest = exports.arena_step(arena) >>> 0;
        const scriptedDigest = exports.arena_step(scripted) >>> 0;
        differed ||= digest !== scriptedDigest;
        state = snapshot(1);
        assert.equal(state.tick, tick + 1);
        assert.equal(state.digest, digest);
        assert.deepEqual(state, JSON.parse(frame.snapshot), 'native snapshot at tick ' + (tick + 1));
        for (const [pool, keys] of Object.entries(fields)) {
            for (const row of state[pool]) assert.deepEqual(Object.keys(row).sort(), keys.split(' ').sort());
        }
        shotsSeen = Math.max(shotsSeen, state.projectiles.length);
    }
    assert.ok(differed, 'neural controllers should differ from the scripted controllers');
    assert.ok(shotsSeen > 0, 'projectiles exercised');
    assert.deepEqual(state.wizards.map(wizard => [wizard.slot, wizard.team]), [[0, 0], [1, 0], [2, 0], [3, 1]]);
    assert.ok(state.castles.some(castle => castle.slot === 0 && castle.team === 0), 'castle built');
    assert.ok(state.spheres.length > 0 && state.creatures.length > 0);
    assert.deepEqual(state.ping, { order: 3, x: 120, y: 84 });
    assert.equal(state.mode, 'coop');
    assert.equal(state.biome, 2);
    assert.equal(state.done, false);
    for (const row of [...state.wizards, ...state.castles, ...state.spheres, ...state.creatures, ...state.projectiles]) {
        assert.ok(row.x >= 0 && row.x < 256 && row.y >= 0 && row.y < 256 && Number.isFinite(row.z));
    }
    for (const wizard of state.wizards) {
        assert.ok(wizard.yaw >= 0 && wizard.yaw < Math.PI * 2);
        assert.ok(Math.abs(wizard.pitch) < Math.PI && Math.abs(wizard.roll) < Math.PI);
        assert.equal(wizard.alive, wizard.life > 0);
    }
    exports.arena_free(ptr, cap);
    exports.arena_destroy(arena);
    exports.arena_destroy(scripted);
    assert.equal(exports.arena_terrain_len(arena), 0);
    console.log(JSON.stringify({
        bytes: wasm.length, imports: imports.length, exports: names.length, policies,
        terrainBytes: terrainLen, gridSize, lavaTiles, ticks: state.tick, digest: state.digest,
        wizards: state.wizards.length, castles: state.castles.length, spheres: state.spheres.length,
        creatures: state.creatures.length, shotsSeen, ping: state.ping, nativeSnapshotsMatched: expected.frames.length,
    }));
}

run().catch(error => { console.error(error); process.exitCode = 1; });
";
