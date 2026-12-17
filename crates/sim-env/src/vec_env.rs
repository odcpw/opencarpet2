//! Environment-major batches with contiguous, disjoint work per scoped worker.

use std::thread;

use crate::arena::MAX_WIZARDS;
use crate::{
    ACTION_LOGITS, ArenaConfig, EnvError, FactoredAction, OBS_DIM, ScriptedTeacher, SkirmishArena,
};

/// Borrowed output buffers. Observations and masks are row-major; one reward
/// and done byte correspond to each row. Done marks the end of the arena's
/// episode, including for wizards that were eliminated earlier.
pub struct BatchOutput<'a> {
    pub observations: &'a mut [f32],
    pub masks: &'a mut [u8],
    pub rewards: &'a mut [f32],
    pub dones: &'a mut [u8],
}

impl BatchOutput<'_> {
    fn validate(&self, rows: usize) -> Result<(), EnvError> {
        if self.observations.len() != rows * OBS_DIM
            || self.masks.len() != rows * ACTION_LOGITS
            || self.rewards.len() != rows
            || self.dones.len() != rows
        {
            return Err(EnvError(
                "batch output size does not match its observation, mask, reward and done shapes",
            ));
        }
        Ok(())
    }
}

pub struct VecEnv {
    arenas: Vec<SkirmishArena>,
    num_threads: usize,
    wizard_slots: usize,
}

impl VecEnv {
    /// Constructs a batch with initial seeds 0 through `num_envs - 1`.
    ///
    /// # Errors
    /// Returns an error for an empty batch, zero workers or invalid arena settings.
    pub fn new(num_envs: usize, num_threads: usize, config: ArenaConfig) -> Result<Self, EnvError> {
        if num_envs == 0 || num_threads == 0 {
            return Err(EnvError("expected positive environment and worker counts"));
        }
        config.validate()?;
        let arenas = (0..num_envs)
            .map(|index| SkirmishArena::new(config, index as u64))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            arenas,
            num_threads,
            wizard_slots: usize::from(config.wizard_slots),
        })
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.arenas.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.arenas.is_empty()
    }

    #[must_use]
    pub fn wizard_slots(&self) -> usize {
        self.wizard_slots
    }

    #[must_use]
    pub fn arena(&self, index: usize) -> Option<&SkirmishArena> {
        self.arenas.get(index)
    }

    /// # Errors
    /// Returns an error unless there is one seed per environment.
    pub fn reset_all(&mut self, seeds: &[u64]) -> Result<(), EnvError> {
        if seeds.len() != self.len() {
            return Err(EnvError("expected one seed per environment"));
        }
        self.for_chunks(seeds, |arenas, seeds| {
            for (arena, &seed) in arenas.iter_mut().zip(seeds) {
                arena.reset(seed);
            }
        });
        Ok(())
    }

    /// Resets one environment without interrupting the remaining episodes.
    ///
    /// # Errors
    /// Returns an error when the environment index is invalid.
    pub fn reset_at(&mut self, index: usize, seed: u64) -> Result<(), EnvError> {
        let arena = self
            .arenas
            .get_mut(index)
            .ok_or(EnvError("invalid environment index"))?;
        arena.reset(seed);
        Ok(())
    }

    /// Snapshot without advancing. In all-wizard mode, rows are ordered by
    /// environment and then wizard slot. Otherwise only slot zero is written.
    ///
    /// # Errors
    /// Returns an error if either buffer has the wrong length.
    pub fn write_observations(
        &self,
        all_wizards: bool,
        obs_out: &mut [f32],
        masks_out: &mut [u8],
    ) -> Result<(), EnvError> {
        let slots = if all_wizards { self.wizard_slots } else { 1 };
        let rows = self.len() * slots;
        if obs_out.len() != rows * OBS_DIM || masks_out.len() != rows * ACTION_LOGITS {
            return Err(EnvError("expected matching observation and mask batches"));
        }
        for (env, arena) in self.arenas.iter().enumerate() {
            write_env_rows(
                arena,
                slots,
                &mut obs_out[env * slots * OBS_DIM..],
                &mut masks_out[env * slots * ACTION_LOGITS..],
            );
        }
        Ok(())
    }

    /// Emit teacher demonstrations for slot zero or every wizard.
    ///
    /// # Errors
    /// Returns an error if the output length does not match the selected shape.
    pub fn teacher_actions(
        &self,
        all_wizards: bool,
        out: &mut [FactoredAction],
    ) -> Result<(), EnvError> {
        let slots = if all_wizards { self.wizard_slots } else { 1 };
        if out.len() != self.len() * slots {
            return Err(EnvError("invalid teacher action batch length"));
        }
        for (arena, actions) in self.arenas.iter().zip(out.chunks_exact_mut(slots)) {
            for (slot, action) in actions.iter_mut().enumerate() {
                *action = ScriptedTeacher::choose(arena, slot);
            }
        }
        Ok(())
    }

    /// Step with one policy action per environment. The teacher controls all
    /// other wizards. Outputs contain the slot-zero rows and the return value
    /// counts actual simulation ticks, excluding frozen episodes.
    ///
    /// # Errors
    /// Returns an error for invalid actions or mismatched batch sizes.
    pub fn step_batch(
        &mut self,
        actions: &[FactoredAction],
        obs_out: &mut [f32],
        masks_out: &mut [u8],
        rewards_out: &mut [f32],
        dones_out: &mut [u8],
    ) -> Result<u64, EnvError> {
        self.step_rows(
            actions,
            &[],
            false,
            BatchOutput {
                observations: obs_out,
                masks: masks_out,
                rewards: rewards_out,
                dones: dones_out,
            },
        )
    }

    /// Advance scripted, allied and rival slots together. `actions` contains
    /// slot zero for each environment. `opponents` contains slots 1 onward in
    /// environment-major order, with `None` selecting the teacher for that row.
    /// Outputs contain every slot in that same environment-major order.
    ///
    /// # Errors
    /// Returns an error for invalid actions or mismatched batch sizes.
    pub fn step_self_play_batch(
        &mut self,
        actions: &[FactoredAction],
        opponents: &[Option<FactoredAction>],
        output: BatchOutput<'_>,
    ) -> Result<u64, EnvError> {
        if opponents.len() != self.len() * (self.wizard_slots - 1) {
            return Err(EnvError(
                "expected one opponent choice for each nonzero wizard slot",
            ));
        }
        self.step_rows(actions, opponents, true, output)
    }

    fn step_rows(
        &mut self,
        actions: &[FactoredAction],
        opponents: &[Option<FactoredAction>],
        all_wizards: bool,
        output: BatchOutput<'_>,
    ) -> Result<u64, EnvError> {
        let env_count = self.len();
        let slots = if all_wizards { self.wizard_slots } else { 1 };
        let other_slots = if all_wizards { slots - 1 } else { 0 };
        if actions.len() != env_count {
            return Err(EnvError("expected one action per environment"));
        }
        if !actions
            .iter()
            .copied()
            .chain(opponents.iter().copied().flatten())
            .all(FactoredAction::is_valid)
        {
            return Err(EnvError("action head value out of range"));
        }
        output.validate(env_count * slots)?;
        let BatchOutput {
            observations,
            masks,
            rewards,
            dones,
        } = output;
        let arenas_per_worker = env_count.div_ceil(self.num_threads);
        let rows_per_worker = arenas_per_worker * slots;
        let mut jobs = self
            .arenas
            .chunks_mut(arenas_per_worker)
            .zip(actions.chunks(arenas_per_worker))
            .zip(observations.chunks_mut(rows_per_worker * OBS_DIM))
            .zip(masks.chunks_mut(rows_per_worker * ACTION_LOGITS))
            .zip(rewards.chunks_mut(rows_per_worker))
            .zip(dones.chunks_mut(rows_per_worker))
            .enumerate()
            .map(
                |(worker, (((((arenas, actions), observations), masks), rewards), dones))| {
                    let start = worker * arenas_per_worker * other_slots;
                    let end = start + arenas.len() * other_slots;
                    let opponents = &opponents[start..end];
                    move || {
                        step_chunk(
                            arenas,
                            actions,
                            opponents,
                            slots,
                            BatchOutput {
                                observations,
                                masks,
                                rewards,
                                dones,
                            },
                        )
                    }
                },
            );
        let Some(mut local) = jobs.next() else {
            return Ok(0);
        };
        if self.num_threads == 1 || env_count == 1 {
            return Ok(local());
        }
        Ok(thread::scope(|scope| {
            let workers: Vec<_> = jobs.map(|job| scope.spawn(job)).collect();
            local()
                + workers
                    .into_iter()
                    .map(|worker| match worker.join() {
                        Ok(ticks) => ticks,
                        Err(panic) => std::panic::resume_unwind(panic),
                    })
                    .sum::<u64>()
        }))
    }

    fn for_chunks<T: Sync>(
        &mut self,
        items: &[T],
        work: impl Fn(&mut [SkirmishArena], &[T]) + Sync,
    ) {
        let chunk_size = self.len().div_ceil(self.num_threads);
        let mut chunks = self
            .arenas
            .chunks_mut(chunk_size)
            .zip(items.chunks(chunk_size));
        if let Some((first, first_items)) = chunks.next() {
            thread::scope(|scope| {
                for (arenas, items) in chunks {
                    let work = &work;
                    scope.spawn(move || work(arenas, items));
                }
                work(first, first_items);
            });
        }
    }
}

fn step_chunk(
    arenas: &mut [SkirmishArena],
    actions: &[FactoredAction],
    opponents: &[Option<FactoredAction>],
    slots: usize,
    output: BatchOutput<'_>,
) -> u64 {
    let BatchOutput {
        observations,
        masks,
        rewards,
        dones,
    } = output;
    let mut ticks = 0;
    let mut arena_actions = [FactoredAction::default(); MAX_WIZARDS];
    for (env, (arena, &action)) in arenas.iter_mut().zip(actions).enumerate() {
        let first = env * slots;
        let last = first + slots;
        if !arena.is_done() {
            arena_actions[0] = action;
            let count = arena.wizard_slots();
            for (slot, action) in arena_actions.iter_mut().enumerate().take(count).skip(1) {
                let index = env * (slots - 1) + slot - 1;
                *action = opponents
                    .get(index)
                    .copied()
                    .flatten()
                    .unwrap_or_else(|| ScriptedTeacher::choose(arena, slot));
            }
        }
        let result = arena.step_valid(&arena_actions[..arena.wizard_slots()]);
        ticks += u64::from(result.ticks);
        write_env_rows(
            arena,
            slots,
            &mut observations[first * OBS_DIM..],
            &mut masks[first * ACTION_LOGITS..],
        );
        rewards[first..last].copy_from_slice(&result.rewards[..slots]);
        dones[first..last].fill(u8::from(result.done));
    }
    ticks
}

fn write_env_rows(arena: &SkirmishArena, slots: usize, obs: &mut [f32], masks: &mut [u8]) {
    for slot in 0..slots {
        arena.observe(slot, &mut obs[slot * OBS_DIM..(slot + 1) * OBS_DIM]);
        masks[slot * ACTION_LOGITS..(slot + 1) * ACTION_LOGITS]
            .copy_from_slice(&arena.mask_for(slot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Biome, Mode};

    struct Buffers {
        obs: Vec<f32>,
        masks: Vec<u8>,
        rewards: Vec<f32>,
        dones: Vec<u8>,
    }

    impl Buffers {
        fn new(rows: usize) -> Self {
            Self {
                obs: vec![0.0; rows * OBS_DIM],
                masks: vec![0; rows * ACTION_LOGITS],
                rewards: vec![0.0; rows],
                dones: vec![0; rows],
            }
        }

        fn output(&mut self) -> BatchOutput<'_> {
            BatchOutput {
                observations: &mut self.obs,
                masks: &mut self.masks,
                rewards: &mut self.rewards,
                dones: &mut self.dones,
            }
        }
    }

    #[test]
    fn self_play_matches_across_worker_counts_and_stops_at_the_tick_limit() {
        let config = ArenaConfig {
            wizard_slots: 3,
            mode: Mode::Coop { allies: 2 },
            biome: Biome::Cave,
            max_ticks: 8,
            ..ArenaConfig::default()
        };
        let mut serial = VecEnv::new(5, 1, config).unwrap();
        let mut parallel = VecEnv::new(5, 3, config).unwrap();
        let seeds = [0, 17, 900, 42, u64::MAX];
        serial.reset_all(&seeds).unwrap();
        parallel.reset_all(&seeds).unwrap();
        let mut a = Buffers::new(15);
        let mut b = Buffers::new(15);
        let mut actions = [FactoredAction::default(); 5];
        let direct = FactoredAction {
            longitudinal: 1,
            lateral: 2,
            ..FactoredAction::default()
        };
        let mut opponents = [None; 10];
        opponents[1] = Some(direct);
        opponents[6] = Some(direct);
        let initial = serial.arena(0).unwrap().wizards[2].pos;
        for expected_ticks in [15, 15, 10, 0] {
            serial.teacher_actions(false, &mut actions).unwrap();
            assert_eq!(
                serial
                    .step_self_play_batch(&actions, &opponents, a.output())
                    .unwrap(),
                expected_ticks
            );
            assert_eq!(
                parallel
                    .step_self_play_batch(&actions, &opponents, b.output())
                    .unwrap(),
                expected_ticks
            );
            assert!(
                a.obs
                    .iter()
                    .map(|f| f.to_bits())
                    .eq(b.obs.iter().map(|f| f.to_bits()))
            );
            assert!(
                a.rewards
                    .iter()
                    .map(|f| f.to_bits())
                    .eq(b.rewards.iter().map(|f| f.to_bits()))
            );
            assert_eq!(a.masks, b.masks);
            assert_eq!(a.dones, b.dones);
        }
        assert_eq!(serial.arena(0).unwrap().wizards[2].throttle, 400);
        assert_ne!(serial.arena(0).unwrap().wizards[2].pos.x, initial.x);
        assert_eq!(a.dones, vec![1; 15]);
        assert!(a.rewards.iter().all(|r| r.to_bits() == 0));
        let frozen = parallel.arena(1).unwrap().state_digest();
        parallel.reset_at(0, 1234).unwrap();
        assert!(!parallel.arena(0).unwrap().is_done());
        assert_eq!(parallel.arena(1).unwrap().state_digest(), frozen);
    }

    #[test]
    fn malformed_batch_is_rejected_before_advancing_or_writing() {
        let mut env = VecEnv::new(2, 2, ArenaConfig::default()).unwrap();
        let digest = env.arena(0).unwrap().state_digest();
        let mut buffers = Buffers::new(2);
        let valid = FactoredAction::default();
        let invalid = FactoredAction {
            spell_op: 28,
            ..valid
        };
        assert!(
            env.step_batch(
                &[valid, invalid],
                &mut buffers.obs,
                &mut buffers.masks,
                &mut buffers.rewards,
                &mut buffers.dones
            )
            .is_err()
        );
        assert!(
            env.step_batch(
                &[valid, valid],
                &mut buffers.obs,
                &mut buffers.masks,
                &mut buffers.rewards,
                &mut []
            )
            .is_err()
        );
        assert!(
            env.step_batch(
                &[valid, valid],
                &mut buffers.obs[..OBS_DIM],
                &mut buffers.masks,
                &mut buffers.rewards,
                &mut buffers.dones
            )
            .is_err()
        );
        assert!(env.reset_all(&[23]).is_err());
        assert_eq!(env.arena(0).unwrap().state_digest(), digest);
        assert!(buffers.obs.iter().all(|x| x.to_bits() == 0));
        assert!(buffers.masks.iter().all(|&x| x == 0));
    }
}
