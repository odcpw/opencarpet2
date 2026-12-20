//! CPU bridge for the existing skirmish checkpoint. Only a partner's movement
//! heads are enabled. Campaign spell selection, recovery and portal entry
//! stay with the mission pilot. The recorded inputs never require a model.
use super::{Scene, Task, delta, hostile, point, position};
use crate::{Case, Result, pilot::mix};
use sim_ai_policy::{
    ACTION_LOGITS, AiBotController, AiModRole, AiPersonality, AiSkillTier, OBS_DIM, SquadOrder,
    load_ai_mod_dir, quantize_obs_f32_to_i8,
};
use sim_core::game_session::{
    GameCommand, LateralControl, LongitudinalControl, PlayerPose, SpellAvailability, SpellHand,
};
use std::{f32::consts::PI, path::Path};

pub(super) struct Partner {
    controller: AiBotController,
    seed: u64,
    pub frames: u32,
    pub changed: u32,
}

pub struct Checkpoint {
    pub sha256: String,
    policy: sim_ai_policy::QuantizedMlpPolicy,
}

impl Checkpoint {
    pub fn load(path: &Path) -> Result<Self> {
        let bundle = load_ai_mod_dir(path)?;
        let (entry, policy) = bundle
            .manifest
            .policies
            .iter()
            .zip(bundle.policies)
            .find(|(entry, _)| {
                entry.personality == AiPersonality::CoopWingman
                    && matches!(entry.role, AiModRole::CoopWingman | AiModRole::Both)
            })
            .ok_or("no co-op wingman checkpoint in Neural Wizards")?;
        Ok(Self {
            sha256: entry.sha256.clone(),
            policy,
        })
    }

    pub(super) fn partners(&self, case: &Case) -> Vec<Partner> {
        (1..case.mode.players())
            .map(|i| Partner {
                controller: AiBotController::new(self.policy.clone(), AiSkillTier::Sorcerer),
                seed: (u64::from(case.seed) << 32) | u64::from(i),
                frames: 0,
                changed: 0,
            })
            .collect()
    }
}

impl Partner {
    pub(super) fn steer(
        &mut self,
        scene: &Scene,
        index: usize,
        task: Task,
        cmd: &mut GameCommand,
    ) -> Result<()> {
        self.controller.set_squad_order(match task {
            Task::Attack(_) => SquadOrder::AttackTarget,
            Task::Gather(_) => SquadOrder::GatherMana,
            Task::Escort(_) => SquadOrder::Escort,
            Task::Travel(_) => return Ok(()),
        });
        let view = &scene.views[index];
        let mut mask = [false; ACTION_LOGITS];
        mask[..24].fill(true);
        // No left cast, right cast or spell operation in the skirmish ABI.
        for head in [24, 26, 28] {
            mask[head] = true;
        }
        let key = mix(self.seed ^ view.tick.rotate_left(16));
        let rng = std::array::from_fn(|i| u32::try_from(mix(key ^ (i as u64)) >> 32).unwrap());
        let obs = quantize_obs_f32_to_i8(&inputs(scene, index, task));
        let action = self.controller.step(&obs, &mask, rng)?;
        let before = (cmd.longitudinal, cmd.lateral, cmd.roll_axis, cmd.pitch_axis);
        cmd.longitudinal = match action.flags & 3 {
            1 => LongitudinalControl::Accelerate,
            2 => LongitudinalControl::Decelerate,
            _ => LongitudinalControl::Coast,
        };
        cmd.lateral = match action.flags & 0x0c {
            4 => LateralControl::Negative,
            8 => LateralControl::Positive,
            _ => LateralControl::Neutral,
        };
        cmd.roll_axis = action.roll;
        cmd.pitch_axis = action.pitch.saturating_neg();
        self.frames += 1;
        self.changed +=
            u32::from(before != (cmd.longitudinal, cmd.lateral, cmd.roll_axis, cmd.pitch_axis));
        Ok(())
    }
}

const SPELLS: [&str; 8] = [
    "spell.fireball",
    "spell.lightning",
    "spell.meteor",
    "spell.shield",
    "spell.heal",
    "spell.speed",
    "spell.castle",
    "spell.possession",
];

fn facing(angle: i16) -> (f32, f32) {
    (f32::from(angle) * PI / 1024.).sin_cos()
}

fn tile(x: u16, y: u16) -> usize {
    usize::from((y & 0xff00) | (x >> 8))
}

// Match sim-env/src/obs.rs. Campaign yaw starts at north, the skirmish
// arena starts at east. Only observed values are filled. Unavailable fields
// such as projectile velocity and terrain hazards remain zero.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn inputs(scene: &Scene, index: usize, task: Task) -> [f32; OBS_DIM] {
    let v = &scene.views[index];
    let pose = v.player_pose;
    let (sin, cos) = facing(pose.yaw.wrapping_sub(512));
    let local = |(x, y)| {
        let dx = f32::from(delta(pose.x, x));
        let dy = f32::from(delta(pose.y, y));
        (
            (dx * cos + dy * sin) / 32768.,
            (dy * cos - dx * sin) / 32768.,
        )
    };
    let terrain = scene.sim.canonical_terrain().planes();
    let floor = |k: usize| f32::from(terrain.ground_heights[k]) * 32.;
    let base = floor(tile(pose.x, pose.y));
    let mut out = [0.; OBS_DIM];
    let (ps, pc) = facing(pose.display_pitch.wrapping_neg());
    let (rs, rc) = facing(pose.roll);
    let vitals = &v.player_vitals;
    let mana = vitals.max_mana.max(1) as f32;
    out[..15].copy_from_slice(&[
        f32::from(pose.x) / 65536.,
        f32::from(pose.y) / 65536.,
        (f32::from(pose.z) - base) / 18432.,
        sin,
        cos,
        ps,
        pc,
        rs,
        rc,
        f32::from(v.player_motion.actual_speed) / 600.,
        f32::from(v.player_motion.target_speed) / 400.,
        f32::from(v.player_motion.strafe_speed) / 180.,
        0.,
        vitals.life as f32 / vitals.max_life.max(1) as f32,
        vitals.mana as f32 / mana,
    ]);
    out[25] = 1.;
    if let Some(c) = v.source_top_status.castle {
        out[15] = f32::from(c.stage) / 8.;
        out[16] = c.life as f32 / c.max_life.max(1) as f32;
        out[17] = c.mana as f32 / c.max_mana.max(1) as f32;
    }
    for (n, id) in SPELLS.iter().enumerate() {
        if let Some(s) = v
            .player_spells
            .iter()
            .find(|s| s.acquired && s.id.as_str() == *id)
        {
            let row = 28 + n * 4;
            let ready = f32::from(s.availability == SpellAvailability::Ready);
            out[row..row + 4].copy_from_slice(&[
                1.,
                (1. + f32::from(s.tier)) / 3.,
                s.mana_cost as f32 / mana,
                ready,
            ]);
            let hand = [(n + 1) as f32 / 26., ready];
            if matches!(s.hand, SpellHand::Left | SpellHand::Both) {
                out[20..22].copy_from_slice(&hand);
            }
            if matches!(s.hand, SpellHand::Right | SpellHand::Both) {
                out[22..24].copy_from_slice(&hand);
            }
        }
    }
    entities(scene, index, local, &mut out);
    if let Some(c) = scene.sim.world_objects().castle().filter(|c| c.active) {
        let (x, y) = local(point(c.position));
        let row = [1., 1., x, y, out[15], out[16], out[17], x.hypot(y)];
        out[644..652].copy_from_slice(&row);
    }
    let progress = &scene.views[0].objective_progress;
    let (x, y) = local(task.target());
    out[708..712].copy_from_slice(&[
        1.,
        progress.completed_count as f32 / progress.total_count.max(1) as f32,
        x,
        y,
    ]);
    out[715] = (scene.views.len() - 1) as f32 / 8.;
    heights(scene, pose, sin, cos, base, &mut out);
    out
}

#[allow(clippy::cast_precision_loss)]
fn entities(
    scene: &Scene,
    index: usize,
    local: impl Fn((u16, u16)) -> (f32, f32),
    out: &mut [f32; OBS_DIM],
) {
    let pose = scene.views[index].player_pose;
    let mut contacts = Vec::new();
    let mut add = |kind, side, x, y, z: i16, life| {
        let (dx, dy) = local((x, y));
        let d = dx.hypot(dy);
        if d <= 0.25 {
            contacts.push([
                kind,
                side,
                dx,
                dy,
                (f32::from(z) - f32::from(pose.z)) / 18432.,
                0.,
                0.,
                0.,
                0.,
                0.,
                life,
                0.,
                0.,
                f32::from(kind > 0.5),
                0.,
                d,
            ]);
        }
    };
    for (i, ally) in scene
        .views
        .iter()
        .enumerate()
        .filter(|(_, a)| a.player_vitals.life > 0)
    {
        if i != index {
            let PlayerPose { x, y, z, .. } = ally.player_pose;
            add(
                0.25,
                1.,
                x,
                y,
                z,
                ally.player_vitals.life as f32 / ally.player_vitals.max_life.max(1) as f32,
            );
        }
    }
    for a in scene.actors.iter().filter(|a| hostile(a)) {
        let p = position(a);
        add(
            0.5,
            -1.,
            p.x,
            p.y,
            p.z,
            a.life.unwrap_or(1) as f32 / a.max_life.unwrap_or(1).max(1) as f32,
        );
    }
    for p in &scene.loose {
        add(0.75, 0., p.x, p.y, p.z, 0.);
    }
    contacts.sort_by(|a, b| a[15].total_cmp(&b[15]));
    for (row, entity) in out[132..644]
        .as_chunks_mut::<16>()
        .0
        .iter_mut()
        .zip(contacts)
    {
        row.copy_from_slice(&entity);
    }
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn heights(
    scene: &Scene,
    pose: PlayerPose,
    sin: f32,
    cos: f32,
    base: f32,
    out: &mut [f32; OBS_DIM],
) {
    let terrain = scene.sim.canonical_terrain().planes();
    let floor = |k: usize| f32::from(terrain.ground_heights[k]) * 32.;
    for i in 0..289 {
        let x = ((i % 17) as f32 - 8.) * 512.;
        let y = ((i / 17) as f32 - 8.) * 512.;
        let k = tile(
            pose.x
                .wrapping_add_signed((x * cos - y * sin).round() as i16),
            pose.y
                .wrapping_add_signed((x * sin + y * cos).round() as i16),
        );
        out[720 + i] = (floor(k) - base) / 5120.;
        let ceiling = terrain.secondary_heights[k];
        out[720 + 578 + i] = if ceiling == 0 {
            1.
        } else {
            ((f32::from(ceiling) * 32. - f32::from(pose.z)) / 6144.).max(0.)
        };
    }
}
