//! Authored Skeleton roots driven by the shared model-9 source callbacks.
use crate::combat::actors::{DamageMailboxMut, DamageWriter};
use crate::native_world::{
    EntitySnapshot,
    campaign_shared_families::{
        self as model9, Model9DamageTarget, Model9ScanTarget, ParticlePose,
    },
    creatures::{
        archer::ArcherChildRequest,
        skeleton::{self, SkeletonAttackTarget},
    },
};
use crate::{FlightWorld, Position};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

// Neutral authored descriptor values. The MC2 adapter keeps its package-bound
// descriptors and particles; authored games do not need those owner bytes.
const SCAN_PERIOD: u16 = 30;
const ATTACK_RANGE: u16 = 4096;
const SIGHT_ANGLE: u16 = 512;
const POSE: ParticlePose = ParticlePose {
    animation_limit: 1,
    array_yaw: 128,
    array_pitch: 128,
    array_roll: 128,
    array_fov: 128,
};

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Skeletons(pub BTreeMap<u16, EntitySnapshot>, u8);
#[derive(Clone, Copy, Debug)]
pub(super) struct Target {
    pub slot: u16,
    pub source_id: u16,
    pub class: u8,
    pub model: u8,
    pub position: Position,
    pub life: i32,
    pub control_flags: u32,
    pub half_width: i16,
}
impl Target {
    fn damage(self) -> Model9DamageTarget {
        Model9DamageTarget {
            source_slot: self.slot,
            source_id: self.source_id,
            class: self.class,
            model: self.model,
        }
    }
}
#[derive(Default)]
pub(super) struct Visit {
    pub shot: Option<ArcherChildRequest>,
    pub death: Option<(Position, i16, i32)>,
    pub prey: Option<(u16, bool)>,
}
impl Skeletons {
    pub fn insert(
        &mut self,
        slot: u16,
        point: Position,
        max_life: i32,
        global_rng: u32,
    ) -> Result<(), String> {
        if slot == 0 || max_life <= 0 || self.0.contains_key(&slot) {
            return Err("invalid or repeated Skeleton slot".into());
        }
        let mut row = model9::construct_skeleton_source(
            slot,
            slot.wrapping_add(global_rng as u16),
            point,
            self.1,
            SCAN_PERIOD,
            POSE,
        );
        self.1 = self.1.wrapping_add(1);
        row.set_max_life(max_life);
        row.set_life(max_life);
        self.0.insert(slot, row);
        Ok(())
    }
    pub fn begin_turn(&mut self, player: Position) {
        for row in self
            .0
            .values_mut()
            .filter(|row| row.active && !row.drawing_disabled())
        {
            crate::native_world::creatures::proximity::advance_raw_creature_proximity(row, player);
        }
    }
    pub fn submit_damage(&mut self, slot: u16, attacker: u16, damage: i32) -> bool {
        let Some(row) = self.0.get_mut(&slot) else {
            return false;
        };
        if !row.active || row.drawing_disabled() || attacker == 0 || attacker == slot || damage <= 0
        {
            return false;
        }
        let mut pending = row.source_upkeep_payload();
        let mut owner = row.source_upkeep_word_62();
        let wrote = DamageMailboxMut::new(&mut pending, &mut owner).submit(
            damage,
            attacker,
            DamageWriter::Ordinary,
        );
        if wrote {
            row.record[98..102].copy_from_slice(&pending.to_le_bytes());
            row.record[102..104].copy_from_slice(&owner.to_le_bytes());
        }
        wrote
    }
    pub fn visit<W: FlightWorld>(
        &mut self,
        slot: u16,
        world: &W,
        targets: &[Target],
    ) -> Result<Visit, String> {
        let row = self
            .0
            .get_mut(&slot)
            .ok_or("Skeleton source row disappeared")?;
        let mut result = Visit::default();
        match row.action {
            72 => {
                model9::step_model9_action72(row, POSE).map_err(|error| error.to_string())?;
            }
            73 => {
                let scans = targets
                    .iter()
                    .copied()
                    .map(|t| Model9ScanTarget {
                        identity: t.damage(),
                        position: t.position,
                        half_width: t.half_width,
                        control_flags: t.control_flags,
                    })
                    .collect::<Vec<_>>();
                let outcome = model9::step_model9_action73(
                    row,
                    world,
                    &[],
                    |slot| {
                        Ok(targets
                            .iter()
                            .copied()
                            .find(|t| t.slot == slot)
                            .map(Target::damage))
                    },
                    POSE,
                    POSE,
                    SCAN_PERIOD,
                    i32::from(ATTACK_RANGE),
                    SIGHT_ANGLE,
                    &scans,
                )
                .map_err(|error| error.to_string())?;
                if let Some(prey) = outcome.prey_to_consume {
                    result.prey = Some((
                        prey,
                        outcome.inherit_identity || row.source_id == super::PLAYER,
                    ));
                }
            }
            74 => {
                let hit = skeleton::consume_skeleton_damage(row, 0, |_| Ok(None))?;
                if hit == 2 {
                    row.set_source_action(76);
                } else if hit == 1 {
                    row.set_source_word_96(row.word_26());
                } else {
                    model9::step_model9_source_movement(row, world)
                        .map_err(|error| error.to_string())?;
                    let target = targets
                        .iter()
                        .copied()
                        .find(|t| t.slot == row.source_word_96());
                    let projected = target.map(|t| SkeletonAttackTarget {
                        class: t.class,
                        model: t.model,
                        life: t.life,
                        control_flags: t.control_flags,
                        position: t.position,
                        half_width: t.half_width,
                    });
                    if skeleton::skeleton_attack_gate(row, projected, SCAN_PERIOD, ATTACK_RANGE)? {
                        let target = target.expect("gate selected target");
                        result.shot = Some(ArcherChildRequest {
                            parent_entity_index: slot,
                            parent_entity_id: row.source_id,
                            parent_word_0x96: row.source_word_96(),
                            parent_roll: row.source_roll(),
                            parent_position: row.position,
                            parent_fov: 0,
                            target_entity_index: target.slot,
                            target_class: target.class,
                            target_model: target.model,
                            target_position: target.position,
                        });
                    }
                }
                if row.action != 74 {
                    row.set_actual_speed(row.minimum_speed());
                    row.particle_parameter_index = Some(201);
                    row.record[94..96].copy_from_slice(&201u16.to_le_bytes());
                    row.record[96] = 0;
                    row.record[97] = POSE.animation_limit;
                    for (offset, value) in [
                        (86, POSE.array_yaw),
                        (88, POSE.array_pitch),
                        (90, POSE.array_roll),
                        (92, POSE.array_fov),
                    ] {
                        row.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
                    }
                    skeleton::finish_skeleton_attack_exit(row);
                }
            }
            76 => row.set_source_action(77),
            77 if row.phase & 7 == 0 => {
                if row.mana > 0 {
                    row.set_entity_rng(model9::next_source_rng16(row.entity_rng));
                }
                result.death = Some((row.position, row.yaw, row.mana));
                row.disable_drawing();
            }
            77 => {}
            action => return Err(format!("unsupported authored Skeleton action {action}")),
        }
        row.set_phase(row.phase.wrapping_add(1));
        Ok(result)
    }
    pub fn hash(&self, digest: &mut Sha256) {
        digest.update([self.1]);
        for (slot, row) in &self.0 {
            digest.update(slot.to_le_bytes());
            digest.update((row.record.len() as u64).to_le_bytes());
            digest.update(&row.record);
        }
    }
}
