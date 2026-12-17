//! Package and evaluate quantized policies against the live skirmish simulator.
use sim_ai_policy::{
    AiBotController, AiModManifest, AiModPolicyEntry, AiModRole, AiPersonality, AiSkillTier,
    JsonPolicyCheckpoint, SquadOrder, load_ai_mod_dir, quantize_obs_f32_to_i8,
};
use sim_env::{ArenaConfig, Mode, OBS_DIM, RewardProfile, ScriptedTeacher, SkirmishArena};
use std::{collections::BTreeMap, error::Error, path::Path, process::Command, time::Instant};

#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().ok_or("expected pack-mod or eval")?;
    let mut options = BTreeMap::new();
    while let Some(flag) = args.next() {
        if !flag.starts_with("--") {
            return Err(format!("invalid option {flag}").into());
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        if options.insert(flag, value).is_some() {
            return Err("duplicate option".into());
        }
    }
    let get = |name: &str| {
        options
            .get(name)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {name}"))
    };
    match command.as_str() {
        "pack-mod" => {
            let dir = Path::new(get("--out-dir")?);
            let entries = [
                (
                    "--duelist",
                    "duelist.carpetai",
                    AiPersonality::AggressiveDuelist,
                    AiModRole::RivalWizard,
                ),
                (
                    "--castle-rusher",
                    "castle_rusher.carpetai",
                    AiPersonality::CastleRusher,
                    AiModRole::RivalWizard,
                ),
                (
                    "--coop-wingman",
                    "coop_wingman.carpetai",
                    AiPersonality::CoopWingman,
                    AiModRole::CoopWingman,
                ),
            ];
            // Validate all checkpoints before creating output files.
            let mut converted = Vec::new();
            for (option, name, personality, role) in entries {
                let checkpoint =
                    JsonPolicyCheckpoint::from_json_bytes(&std::fs::read(get(option)?)?)?;
                converted.push((name, personality, role, checkpoint.to_carpetai_bytes()?));
            }
            std::fs::create_dir_all(dir)?;
            let mut policies = Vec::new();
            for (name, personality, role, bytes) in converted {
                let path = dir.join(name);
                std::fs::write(&path, bytes)?;
                let output = Command::new("sha256sum").arg(&path).output()?;
                if !output.status.success() {
                    return Err("sha256sum failed".into());
                }
                let hash = String::from_utf8(output.stdout)?
                    .split_whitespace()
                    .next()
                    .ok_or("missing digest")?
                    .to_owned();
                policies.push(AiModPolicyEntry {
                    personality,
                    role,
                    path: name.into(),
                    sha256: hash,
                });
            }
            let manifest = AiModManifest {
                schema: "carpet-ai-mod/v1".into(),
                id: "neural-wizards".into(),
                name: "Neural Wizards".into(),
                version: "1.0.0".into(),
                author: "Carpet AI".into(),
                policies,
            };
            std::fs::write(
                dir.join("ai-mod.json"),
                serde_json::to_vec_pretty(&manifest)?,
            )?;
            load_ai_mod_dir(dir)?;
            eprintln!(
                "Verified {} policies in {}",
                manifest.policies.len(),
                dir.display()
            );
        }
        "eval" => {
            let loaded = load_ai_mod_dir(Path::new(get("--mod-dir")?))?;
            let episodes: u32 = get("--episodes")?.parse()?;
            if episodes == 0 {
                return Err("episodes must be positive".into());
            }
            let seed: u64 = get("--seed")?.parse()?;
            let tier = match options.get("--tier").map_or("sorcerer", String::as_str) {
                "apprentice" => AiSkillTier::Apprentice,
                "sorcerer" => AiSkillTier::Sorcerer,
                "archmage" => AiSkillTier::Archmage,
                _ => return Err("invalid tier".into()),
            };
            let mut totals = [0.0_f64; 3];
            let mut micros = 0.0;
            let mut calls = 0_u64;
            let mut digest = 0xcbf2_9ce4_8422_2325_u64;
            for (index, personality) in [
                AiPersonality::AggressiveDuelist,
                AiPersonality::CastleRusher,
                AiPersonality::CoopWingman,
            ]
            .into_iter()
            .enumerate()
            {
                let policy_index = loaded
                    .manifest
                    .policies
                    .iter()
                    .position(|entry| entry.personality == personality)
                    .ok_or("missing personality")?;
                for episode in 0..if index == 2 {
                    episodes.checked_mul(4).ok_or("too many episodes")?
                } else {
                    episodes
                } {
                    let mut config = ArenaConfig {
                        max_ticks: 600,
                        ..ArenaConfig::default()
                    };
                    config.reward_profile = [
                        RewardProfile::AggressiveDuelist,
                        RewardProfile::CastleRusher,
                        RewardProfile::CoopWingman,
                    ][index];
                    if index == 2 {
                        config.mode = Mode::Coop { allies: 2 };
                        config.wizard_slots = 3;
                    }
                    let episode_seed = seed
                        .wrapping_add(u64::from(episode))
                        .wrapping_add((index as u64) << 32);
                    let mut arena = SkirmishArena::new(config, episode_seed)?;
                    if index == 2 {
                        let order = [
                            SquadOrder::Escort,
                            SquadOrder::GatherMana,
                            SquadOrder::AttackTarget,
                            SquadOrder::DefendCastle,
                        ][episode as usize % 4];
                        arena.set_smart_ping(
                            order,
                            Some((
                                (episode_seed % 256) as i32,
                                ((episode_seed / 256) % 256) as i32,
                            )),
                        );
                    }
                    let mut controller =
                        AiBotController::new(loaded.policies[policy_index].clone(), tier);
                    let teacher = ScriptedTeacher;
                    let mut rng = episode_seed;
                    while !arena.is_done() {
                        let mut obs = [0.0; OBS_DIM];
                        arena.write_observation(&mut obs)?;
                        let mask = arena.action_mask().map(|x| x != 0);
                        let words = std::array::from_fn(|_| {
                            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                            (rng >> 32) as u32
                        });
                        let start = Instant::now();
                        let command =
                            controller.step(&quantize_obs_f32_to_i8(&obs), &mask, words)?;
                        micros += start.elapsed().as_secs_f64() * 1e6;
                        calls += 1;
                        let mut commands = vec![command];
                        for slot in 1..arena.wizard_slots() {
                            commands.push(teacher.action(&arena, slot)?.to_player_command());
                        }
                        totals[index] += f64::from(arena.step_commands(&commands)?.rewards[0]);
                    }
                    digest ^= arena.state_digest();
                    digest = digest.wrapping_mul(0x100_0000_01b3);
                }
            }
            println!(
                "{}",
                serde_json::json!({"duelist_avg_reward": totals[0] / f64::from(episodes), "rusher_avg_reward": totals[1] / f64::from(episodes), "wingman_avg_reward": totals[2] / (4.0 * f64::from(episodes)), "avg_inference_us": micros / calls as f64, "deterministic_digest": format!("{digest:016x}")})
            );
        }
        _ => return Err("expected pack-mod or eval".into()),
    }
    Ok(())
}
