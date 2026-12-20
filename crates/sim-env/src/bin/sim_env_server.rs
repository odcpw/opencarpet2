//! Binary stdio bridge for trainers launched with `subprocess.Popen`.
//!
//! There is no handshake. Launch arguments fix the number of rows. A client
//! sends one request at a time and reads the entire reply before sending the
//! next request. All numbers wider than one byte are little-endian. Floats
//! are IEEE-754 f32. Arrays are contiguous and environment-major.
//!
//! * RESET (1): u32 count, followed by count pairs (u32 environment, u64 seed).
//!   Reply: f32[rows,1587], u8[rows,56]. Count zero reads the current batch.
//! * STEP (2): u8[rows,7] in policy-head order. Reply: f32[rows,1587],
//!   u8[rows,56], f32[rows] rewards, u8[rows] dones.
//! * `TEACHER_ACTIONS` (3): no payload. Reply: u8[rows,7].
//! * QUIT (4): no payload or reply. EOF at a request boundary also exits.
//!
//! By default there is one row per environment and the teacher controls
//! nonzero slots. With --all-wizards there is one row per wizard, in slot
//! order within each environment. For nonzero slots only, seven 255 bytes
//! can replace the action to delegate that wizard to the teacher for a step.
//! An episode freezes once done. Use RESET to restart any finished arenas
//! without interrupting the others. Invalid messages exit with a diagnostic
//! on stderr and a nonzero status.

use std::error::Error;
use std::io::{self, BufReader, BufWriter, Read, Write};

use sim_env::{
    ACTION_LOGITS, ArenaConfig, BatchOutput, Biome, FactoredAction, Mode, OBS_DIM, RewardProfile,
    VecEnv,
};

const RESET: u8 = 1;
const STEP: u8 = 2;
const TEACHER_ACTIONS: u8 = 3;
const QUIT: u8 = 4;
const USAGE: &str = "sim_env_server [--envs 64] [--threads N] [--frame-skip 3] [--wizard-slots 2]
  [--biome day|night|cave] [--coop 2|3|4] [--max-ticks 1800]
  [--reward aggressive-duelist|castle-rusher|coop-wingman] [--all-wizards]

Binary v1, little-endian, no handshake. Opcodes are single bytes.
  1 RESET u32 count + count pairs (u32 index, u64 seed), reply observations + masks
  2 STEP u8[rows,7], reply observations + masks + rewards + dones
  3 TEACHER_ACTIONS no payload, reply u8[rows,7]
  4 QUIT no payload or reply

RESET with count 0 reads the current batch. STEP actions use policy-head order.
Observations are f32[rows,1587], masks u8[rows,56], rewards f32[rows], dones u8[rows].
Rows are environment-major and slot-major with --all-wizards. Seven 255 bytes
delegate a nonzero slot to the teacher with --all-wizards.";

fn main() -> Result<(), Box<dyn Error>> {
    let mut envs: usize = 64;
    let mut threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let mut config = ArenaConfig::default();
    let mut all_wizards = false;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--all-wizards" => {
                all_wizards = true;
                continue;
            }
            _ => (),
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {flag}"))?;
        match flag.as_str() {
            "--envs" => envs = value.parse()?,
            "--threads" => threads = value.parse()?,
            "--wizard-slots" => config.wizard_slots = value.parse()?,
            "--frame-skip" => config.frame_skip = value.parse()?,
            "--max-ticks" => config.max_ticks = value.parse()?,
            "--coop" => {
                config.mode = Mode::Coop {
                    allies: value.parse()?,
                }
            }
            "--biome" => {
                config.biome = match value.as_str() {
                    "day" => Biome::Day,
                    "night" => Biome::Night,
                    "cave" => Biome::Cave,
                    _ => return Err(format!("unknown biome {value}").into()),
                }
            }
            "--reward" => {
                config.reward_profile = match value.as_str() {
                    "aggressive-duelist" => RewardProfile::AggressiveDuelist,
                    "castle-rusher" => RewardProfile::CastleRusher,
                    "coop-wingman" => RewardProfile::CoopWingman,
                    _ => return Err(format!("unknown reward profile {value}").into()),
                }
            }
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }

    let batch = VecEnv::new(envs, threads, config)?;
    serve(
        batch,
        all_wizards,
        BufReader::with_capacity(64 * 1024, io::stdin().lock()),
        BufWriter::with_capacity(64 * 1024, io::stdout().lock()),
    )
}

fn serve(
    mut batch: VecEnv,
    all_wizards: bool,
    mut input: impl Read,
    mut output: impl Write,
) -> Result<(), Box<dyn Error>> {
    let slots = if all_wizards { batch.wizard_slots() } else { 1 };
    let rows = slots * batch.len();
    let mut obs = vec![0.0; rows * OBS_DIM];
    let mut masks = vec![0; rows * ACTION_LOGITS];
    let mut rewards = vec![0.0; rows];
    let mut dones = vec![0; rows];
    let mut actions = vec![FactoredAction::default(); batch.len()];
    let mut opponents = vec![None; rows - batch.len()];
    let mut teacher = vec![FactoredAction::default(); rows];
    let mut action_bytes = vec![0; rows * 7];
    let mut float_bytes = vec![0; obs.len() * 4];
    let mut resets = Vec::with_capacity(batch.len());
    let mut seeds = vec![0; batch.len()];
    let mut opcode = [0];
    loop {
        match input.read(&mut opcode) {
            Ok(0) => break,
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        }
        match opcode[0] {
            RESET => {
                resets.clear();
                let count = u32::from_le_bytes(read_array(&mut input)?) as usize;
                if count > batch.len() {
                    return Err("RESET count exceeds batch size".into());
                }
                for _ in 0..count {
                    let index = u32::from_le_bytes(read_array(&mut input)?) as usize;
                    let seed = u64::from_le_bytes(read_array(&mut input)?);
                    if index >= batch.len() {
                        return Err("RESET environment index out of range".into());
                    }
                    resets.push((index, seed));
                }
                if count == batch.len()
                    && resets
                        .iter()
                        .enumerate()
                        .all(|(index, (env, _))| index == *env)
                {
                    for (out, &(_, seed)) in seeds.iter_mut().zip(&resets) {
                        *out = seed;
                    }
                    batch.reset_all(&seeds)?;
                } else {
                    for &(index, seed) in &resets {
                        batch.reset_at(index, seed)?;
                    }
                }
                batch.write_observations(all_wizards, &mut obs, &mut masks)?;
                write_floats(&mut output, &obs, &mut float_bytes)?;
                output.write_all(&masks)?;
            }
            STEP => {
                input.read_exact(&mut action_bytes)?;
                for (env, group) in action_bytes.chunks_exact(slots * 7).enumerate() {
                    actions[env] = FactoredAction::from_bytes(group[..7].try_into()?);
                    for (other, &row) in group[7..].as_chunks::<7>().0.iter().enumerate() {
                        opponents[env * (slots - 1) + other] =
                            (row != [255; 7]).then_some(FactoredAction::from_bytes(row));
                    }
                }
                if all_wizards {
                    batch.step_self_play_batch(
                        &actions,
                        &opponents,
                        BatchOutput {
                            observations: &mut obs,
                            masks: &mut masks,
                            rewards: &mut rewards,
                            dones: &mut dones,
                        },
                    )?;
                } else {
                    batch.step_batch(&actions, &mut obs, &mut masks, &mut rewards, &mut dones)?;
                }
                write_floats(&mut output, &obs, &mut float_bytes)?;
                output.write_all(&masks)?;
                write_floats(&mut output, &rewards, &mut float_bytes)?;
                output.write_all(&dones)?;
            }
            TEACHER_ACTIONS => {
                batch.teacher_actions(all_wizards, &mut teacher)?;
                for (row, action) in action_bytes.as_chunks_mut::<7>().0.iter_mut().zip(&teacher) {
                    row.copy_from_slice(&action.to_bytes());
                }
                output.write_all(&action_bytes)?;
            }
            QUIT => break,
            _ => return Err(format!("unknown opcode {}", opcode[0]).into()),
        }
        output.flush()?;
    }
    Ok(())
}

fn read_array<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn write_floats(output: &mut impl Write, values: &[f32], bytes: &mut [u8]) -> io::Result<()> {
    let bytes = &mut bytes[..values.len() * 4];
    for (word, value) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        word.copy_from_slice(&value.to_le_bytes());
    }
    output.write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_frames_round_trip_with_per_arena_reset() {
        let config = ArenaConfig {
            max_ticks: 1,
            ..ArenaConfig::default()
        };
        let batch = VecEnv::new(2, 2, config).unwrap();
        let mut requests = vec![RESET];
        requests.extend(2_u32.to_le_bytes());
        for (env, seed) in [(0_u32, 123_u64), (1, 456)] {
            requests.extend(env.to_le_bytes());
            requests.extend(seed.to_le_bytes());
        }
        requests.push(TEACHER_ACTIONS);
        requests.push(STEP);
        requests.extend(FactoredAction::default().to_bytes());
        requests.extend([255; 7]);
        requests.extend(FactoredAction::default().to_bytes());
        requests.extend(FactoredAction::default().to_bytes());
        requests.push(RESET);
        requests.extend(1_u32.to_le_bytes());
        requests.extend(0_u32.to_le_bytes());
        requests.extend(123_u64.to_le_bytes());
        requests.push(QUIT);

        let mut replies = Vec::new();
        serve(batch, true, requests.as_slice(), &mut replies).unwrap();
        let rows = 4;
        let obs_bytes = rows * OBS_DIM * 4;
        let snapshot = obs_bytes + rows * ACTION_LOGITS;
        let step_begin = snapshot + rows * 7;
        let partial_reset_begin = step_begin + snapshot + rows * 5;
        assert_eq!(replies.len(), partial_reset_begin + snapshot);
        assert_eq!(
            &replies[partial_reset_begin - rows..partial_reset_begin],
            &[1; 4]
        );
        let env_bytes = obs_bytes / 2;
        assert_eq!(
            &replies[..env_bytes],
            &replies[partial_reset_begin..partial_reset_begin + env_bytes]
        );
        assert_eq!(
            &replies[step_begin + env_bytes..step_begin + obs_bytes],
            &replies[partial_reset_begin + env_bytes..partial_reset_begin + obs_bytes]
        );

        let first_action: [u8; 7] = replies[snapshot..snapshot + 7].try_into().unwrap();
        assert!(FactoredAction::from_bytes(first_action).is_valid());
        let mut arena = sim_env::SkirmishArena::new(config, 123).unwrap();
        arena.reset(123);
        let mut obs = [0.0; OBS_DIM];
        arena.write_observation(&mut obs).unwrap();
        assert!(
            replies[..OBS_DIM * 4]
                .iter()
                .copied()
                .eq(obs.into_iter().flat_map(f32::to_le_bytes))
        );
    }

    #[test]
    fn truncated_request_fails_without_writing_a_response() {
        let batch = VecEnv::new(1, 1, ArenaConfig::default()).unwrap();
        let mut replies = Vec::new();
        assert!(serve(batch, false, &[STEP, 0][..], &mut replies).is_err());
        assert!(replies.is_empty());
    }
}
