//! Throughput and seeded-reset conformance benchmark for the training API.

use std::error::Error;
use std::time::Instant;

use sim_env::{ACTION_LOGITS, ArenaConfig, FactoredAction, OBS_DIM, VecEnv};

const USAGE: &str = "sim_env_bench [--envs 64] [--steps 500] [--threads 16] [--frame-skip 3]";

fn main() -> Result<(), Box<dyn Error>> {
    let mut envs = 64;
    let mut steps = 500_u32;
    let mut threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut config = ArenaConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "--help" {
            println!("{USAGE}");
            return Ok(());
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--envs" => envs = value.parse()?,
            "--steps" => steps = value.parse()?,
            "--threads" => threads = value.parse()?,
            "--frame-skip" => config.frame_skip = value.parse()?,
            _ => return Err(format!("unknown option {flag}. {USAGE}").into()),
        }
    }
    if steps == 0 {
        return Err("--steps must be positive".into());
    }
    let mut batch = VecEnv::new(envs, threads, config)?;
    let seeds = (0..envs)
        .map(|index| 7307 + index as u64)
        .collect::<Vec<_>>();
    let mut obs = vec![0.0; envs * OBS_DIM];
    let mut masks = vec![0; envs * ACTION_LOGITS];
    let mut rewards = vec![0.0; envs];
    let mut dones = vec![0; envs];
    let mut actions = vec![FactoredAction::default(); envs];
    batch.reset_all(&seeds)?;
    batch.write_observations(false, &mut obs, &mut masks)?;
    let expected_obs = obs.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
    let expected_masks = masks.clone();
    let expected_digests = (0..envs)
        .map(|index| batch.arena(index).unwrap().state_digest())
        .collect::<Vec<_>>();
    for _ in 0..8 {
        batch.teacher_actions(false, &mut actions)?;
        batch.step_batch(&actions, &mut obs, &mut masks, &mut rewards, &mut dones)?;
    }
    batch.reset_all(&seeds)?;
    batch.write_observations(false, &mut obs, &mut masks)?;
    assert!(obs.iter().map(|f| f.to_bits()).eq(expected_obs));
    assert_eq!(masks, expected_masks);
    for (index, digest) in expected_digests.into_iter().enumerate() {
        assert_eq!(batch.arena(index).unwrap().state_digest(), digest);
    }
    println!("seeded_reset=bit_exact");

    let start = Instant::now();
    let mut ticks = 0;
    let mut episodes = 0_u64;
    for step in 0..steps {
        batch.teacher_actions(false, &mut actions)?;
        ticks += batch.step_batch(&actions, &mut obs, &mut masks, &mut rewards, &mut dones)?;
        for (index, &done) in dones.iter().enumerate() {
            if done != 0 {
                batch.reset_at(
                    index,
                    seeds[index].wrapping_add((u64::from(step) + 1) * 65_537),
                )?;
                episodes += 1;
            }
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    #[allow(clippy::cast_precision_loss)] // Timing rates are approximate.
    let env_steps = envs as f64 * f64::from(steps);
    #[allow(clippy::cast_precision_loss)] // Timing rates are approximate.
    let tick_rate = ticks as f64 / seconds;
    println!(
        "envs={envs} steps={steps} threads={threads} frame_skip={} episodes={episodes}",
        config.frame_skip
    );
    println!("elapsed_seconds={seconds:.6}");
    println!("env_steps_per_sec={:.0}", env_steps / seconds);
    println!("sim_ticks_per_sec={tick_rate:.0}");
    Ok(())
}
