//! CPU-only campaign benchmark. Run with a local game manifest and optionally
//! a JSON object containing a "commands" array of ordinary GameCommand inputs.
//! Without a flight, measure 600 neutral ticks. Compare the final receipts
//! across builds before interpreting the timings.
//!
//! Usage: campaign_perf MANIFEST [FLIGHT] [--players 2..4] [--pvp] [--probe-copies] [--probe-hashes]
//! The first pilot follows the recording. Other players fly and cast on
//! staggered ticks. Verification uses the network checkpoint interval plus
//! the final turn and is timed separately.
//! With --probe-copies, sample the cost of cloning and dropping the live
//! campaign as its history grows. With --probe-hashes, collect the production
//! fingerprint and its latency after every turn, including silent turns.
//! Run throughput comparisons separately since probes can warm the caches.

use sim_core::campaign::backend::{Mc2CampaignInputs, Mc2RuntimePackageResolver};
use sim_core::game_definition::game_manifest::GameManifest;
use sim_core::game_runtime::GameRuntime;
use sim_core::game_session::{GameCommand, LongitudinalControl, TurnBatch};
use sim_net::peer::DIGEST_INTERVAL_TICKS;
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

#[derive(serde::Deserialize)]
struct Flight {
    commands: Vec<GameCommand>,
}

#[derive(serde::Serialize)]
struct CopySample {
    turn: usize,
    effects_produced: u64,
    clone_and_drop_us: f64,
}

#[derive(serde::Serialize)]
struct HashSample {
    state_hash: String,
    elapsed_us: f64,
}

fn sample_hash(source: &sim_core::campaign::CampaignSession) -> HashSample {
    let start = Instant::now();
    let hash = source.state_hash();
    let elapsed = start.elapsed();
    HashSample {
        state_hash: hash.to_string(),
        elapsed_us: elapsed.as_secs_f64() * 1e6,
    }
}

fn sample_copies(turn: usize, source: &sim_core::campaign::CampaignSession) -> CopySample {
    const COPIES: u32 = 64;
    let start = Instant::now();
    for _ in 0..COPIES {
        drop(black_box(black_box(source).clone()));
    }
    let elapsed = start.elapsed();
    CopySample {
        turn,
        effects_produced: source.effect_cursor().next_sequence,
        clone_and_drop_us: elapsed.as_secs_f64() * 1e6 / f64::from(COPIES),
    }
}

fn multiplayer_turn(slots: &[u8], tick: usize, pilot: GameCommand) -> TurnBatch<GameCommand> {
    let mut batch = TurnBatch::default();
    batch.commands[usize::from(slots[0])] = Some(pilot);
    for (index, &slot) in slots.iter().enumerate().skip(1) {
        let phase = (tick + 23 - index) % 23;
        batch.commands[usize::from(slot)] = Some(GameCommand {
            roll_axis: if tick % 50 < 32 { 20 } else { -10 } * index as i8,
            longitudinal: if tick % 80 < 32 {
                LongitudinalControl::Accelerate
            } else {
                LongitudinalControl::Coast
            },
            cast_left: phase == 0,
            cast_left_held: phase < 4,
            ..GameCommand::default()
        });
    }
    batch
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().expect("provide the campaign game manifest");
    let mut flight = None;
    let mut players = 1u8;
    let mut pvp = false;
    let mut probe_copies = false;
    let mut probe_hashes = false;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--players") => {
                players = args
                    .next()
                    .expect("missing player count")
                    .to_string_lossy()
                    .parse()
                    .expect("invalid player count");
                assert!((1..=4).contains(&players), "expected 1 to 4 players");
            }
            Some("--pvp") => pvp = true,
            Some("--probe-copies") => probe_copies = true,
            Some("--probe-hashes") => probe_hashes = true,
            Some(s) if s.starts_with('-') => panic!("unknown option: {s}"),
            _ if flight.is_none() => flight = Some(arg),
            _ => panic!("expected at most one flight"),
        }
    }
    assert!(!pvp || players > 1, "PvP requires at least two players");
    let commands = flight.map_or_else(
        || vec![GameCommand::default(); 600],
        |file| {
            let bytes = std::fs::read(file).expect("read flight");
            serde_json::from_slice::<Flight>(&bytes)
                .expect("parse flight")
                .commands
        },
    );
    assert!(!commands.is_empty(), "empty flight");
    let mut timings = Vec::with_capacity(commands.len());
    let start = Instant::now();
    let manifest = GameManifest::read(Path::new(&path)).expect("read manifest");
    let resolver = Mc2RuntimePackageResolver::load(manifest.packages.into_iter().map(|package| {
        Mc2CampaignInputs {
            package_root: package.package_dir.into(),
            owner_cache: package.owner_cache_path.map(Into::into),
            dynamic_lighting_enabled: true,
            authored_workspace: package.authored_workspace_path.map(Into::into),
            castle_gameplay_cache: package.gameplay_cache_path.map(Into::into),
        }
    }))
    .expect("load campaign");
    assert_eq!(resolver.flow().game_id().as_str(), manifest.game_id);
    let mut runtime = GameRuntime::title(1).unwrap();
    let guard = runtime.identity().guard();
    resolver.new_game(&mut runtime, guard).unwrap();
    let guard = runtime.identity().guard();
    resolver.open_pending(&mut runtime, guard, 1).unwrap();
    let slots = if players > 1 {
        runtime
            .session_mut()
            .unwrap()
            .backend_mut()
            .configure_coop_roster(players, if pvp { 3 } else { 0 })
            .expect("admit multiplayer roster")
    } else {
        Vec::new()
    };
    let open = start.elapsed();

    // Match the interactive player. Leave full-state hashing and JSON output
    // outside the timed region, with no renderer, audio device or wall clock pacing.
    let mut checkpoints = Vec::new();
    let mut copy_samples = Vec::new();
    let mut hash_samples = Vec::new();
    let mut verification = std::time::Duration::ZERO;
    let turns = commands.len();
    for (turn, command) in (1..).zip(commands) {
        let guard = runtime.session().unwrap().identity().guard();
        let start = Instant::now();
        if slots.is_empty() {
            runtime.advance_campaign_player(guard, command).unwrap();
            black_box(runtime.session().unwrap().backend().render_observation());
        } else {
            let batch = multiplayer_turn(&slots, turn, command);
            runtime.step_campaign_turn_batch(guard, batch).unwrap();
            let backend = runtime.session_mut().unwrap().backend_mut();
            for &slot in &slots {
                backend.set_viewer_slot(Some(usize::from(slot))).unwrap();
                black_box(backend.render_observation());
            }
            backend.set_viewer_slot(None).unwrap();
        }
        timings.push(start.elapsed());
        let copy_due = probe_copies && (turn == 1 || turn % 100 == 0 || turn == turns);
        if probe_hashes || copy_due {
            let source = runtime
                .session()
                .unwrap()
                .backend()
                .campaign_presentation_source();
            if probe_hashes {
                hash_samples.push(sample_hash(source));
            }
            if copy_due {
                copy_samples.push(sample_copies(turn, source));
            }
        }
        if players > 1 && ((turn as u64).is_multiple_of(DIGEST_INTERVAL_TICKS) || turn == turns) {
            let start = Instant::now();
            let digest = runtime.session().unwrap().shared_gameplay_digest().unwrap();
            verification += start.elapsed();
            checkpoints.push(
                digest
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
            );
        }
    }
    let final_state = runtime.session().unwrap().snapshot().value;
    timings.sort_unstable();
    let ms = |percent: usize| {
        timings[(timings.len() * percent).div_ceil(100) - 1].as_secs_f64() * 1000.0
    };
    let elapsed: std::time::Duration = timings.iter().sum();
    println!(
        "{}",
        serde_json::json!({
            "players": players, "pvp": pvp,
            "checkpoints": checkpoints,
            "copy_samples": copy_samples,
            "hash_samples": hash_samples,
            "verification_ms": verification.as_secs_f64() * 1000.0,
            "ticks": timings.len(),
            "open_ms": open.as_secs_f64() * 1000.0,
            "ticks_per_second": timings.len() as f64 / elapsed.as_secs_f64(),
            "p50_ms": ms(50), "p95_ms": ms(95), "p99_ms": ms(99),
            "state_hash": final_state.state_hash.to_string(),
            "terrain_hash": final_state.terrain_hash.to_string(),
            "journal_sha256": final_state.effect_journal_sha256,
        })
    );
}
