//! Owner-free carriers for the shared Cave creature constructor and callback.

use crate::{
    FlightWorld, Position,
    combat::actors::{DamageMailboxMut, DamageWriter},
    native_world::{
        FireballCollisionTarget, MapType,
        creatures::{
            archer::ArrowCollisionTarget,
            creature_24::{self, Creature24Context, Creature24State, SOURCE_MODEL, Target},
            proximity::ProximityCountdown,
        },
        next_rng16,
    },
    slot_arena::SlotHandle,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sim_definition::authored_class::AuthoredGroundCreatureProperties;
use std::collections::BTreeMap;

#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) struct CaveCreatures {
    pub rows: BTreeMap<u16, Creature24State>,
    phase: u8,
}

#[derive(Default)]
pub(super) struct Visit {
    pub contact: Option<(u16, i32, u16)>,
    pub death: Option<(Position, i16, i32, u16, bool)>,
    pub sound: Option<Position>,
}

impl CaveCreatures {
    pub fn is_uninitialized(&self) -> bool {
        self.rows.is_empty() && self.phase == 0
    }

    pub fn insert(
        &mut self,
        handle: SlotHandle,
        position: Position,
        max_life: i32,
        global_rng: u32,
        policy: Option<AuthoredGroundCreatureProperties>,
    ) -> Result<(), String> {
        if max_life <= 0 || self.rows.contains_key(&handle.slot) {
            return Err("invalid Cave creature health or duplicated slot".into());
        }
        let mut row = creature_24::construct(
            handle.slot,
            handle.generation,
            handle.slot.wrapping_add(global_rng as u16),
            position,
            MapType::Cave,
            &mut self.phase,
        )
        .ok_or("Cave creature constructor rejected Cave terrain")?;
        row.life = max_life;
        row.max_life = max_life;
        if let Some(policy) = policy {
            let rules = policy.cave_rules();
            row.speed = policy.initial_speed.unwrap_or(rules.maximum_speed);
            row.minimum_speed = rules.minimum_speed;
            row.maximum_speed = rules.maximum_speed;
            row.damage = rules.attack_damage;
        }
        self.rows.insert(handle.slot, row);
        Ok(())
    }

    pub fn hidden(&self, slot: u16) -> bool {
        self.rows
            .get(&slot)
            .is_some_and(|row| row.drawing_disabled())
    }

    pub fn freeze(&mut self, player: Position) -> Vec<u16> {
        self.rows
            .iter_mut()
            .rev()
            .filter_map(|(&slot, row)| {
                if row.drawing_disabled() {
                    return None;
                }
                // Ordinary group and reset births have no proximity-start delay.
                let mut countdown = ProximityCountdown {
                    remaining: row.proximity,
                    delay: 0,
                };
                countdown.step(row.life, row.control_flags, row.position, player);
                row.proximity = countdown.remaining;
                Some(slot)
            })
            .collect()
    }

    pub fn submit_damage(
        &mut self,
        slot: u16,
        damage: i32,
        attacker: u16,
        writer: DamageWriter,
    ) -> bool {
        let Some(row) = self
            .rows
            .get_mut(&slot)
            .filter(|row| row.active && !row.drawing_disabled())
        else {
            return false;
        };
        DamageMailboxMut::new(&mut row.pending_damage, &mut row.pending_attacker)
            .submit(damage, attacker, writer)
    }

    pub fn visit(
        &mut self,
        slot: u16,
        terrain: &dyn FlightWorld,
        targets: &[Target],
        class3: &[u16],
        model24: &[u16],
        policy: Option<AuthoredGroundCreatureProperties>,
    ) -> Result<Visit, String> {
        let row = self
            .rows
            .get_mut(&slot)
            .ok_or("missing authored Cave creature")?;
        let source_position = row.position;
        if let Some(policy) = policy {
            row.rules = policy.cave_rules();
        }
        let mut context = Creature24Context {
            terrain,
            targets,
            class3,
            model24,
            class5: &[],
            stage_runtime: None,
        };
        let effects = creature_24::step(row, &mut context)
            .ok_or_else(|| format!("unsupported authored Cave creature action {}", row.action))?;
        row.phase = row.phase.wrapping_add(1);
        let death = if effects.kill {
            if row.mana > 0 {
                row.rng = next_rng16(row.rng);
            }
            row.hide();
            Some((
                row.position,
                row.yaw,
                row.mana,
                row.source_id,
                row.control_flags & 0x10_0000 == 0,
            ))
        } else {
            None
        };
        if effects.expire {
            row.hide();
        }
        Ok(Visit {
            contact: effects.melee,
            death,
            sound: effects.sound.map(|_| source_position),
        })
    }

    pub fn hash(&self, digest: &mut Sha256) {
        if !self.is_uninitialized() {
            digest.update(b"authored-cave-creature/v1");
            digest.update([self.phase]);
            for row in self.rows.values() {
                digest.update(serde_json::to_vec(row).expect("Cave creature state serializes"));
            }
        }
    }
}

pub(super) fn target(row: &Creature24State) -> Target {
    Target {
        slot: row.slot,
        source_id: row.source_id,
        class: 5,
        model: SOURCE_MODEL,
        action: row.action,
        life: row.life,
        flags: row.control_flags,
        position: row.position,
        yaw: row.yaw,
        roll: row.roll,
        previous: row.previous,
        next: row.next,
        target: row.target,
        attacker: row.attacker,
        killer: row.killer,
        half_width: row.half_width,
        stage: row.stage,
    }
}

pub(super) fn collision_target(row: &Creature24State) -> ArrowCollisionTarget {
    ArrowCollisionTarget {
        target: FireballCollisionTarget {
            source_slot: row.slot,
            source_id: row.source_id,
            class: 5,
            model: SOURCE_MODEL,
            position: row.position,
            half_width: row.half_width,
            vertical_offset: row.vertical_extent,
            half_height: row.half_height,
        },
        half_depth: row.half_width,
        control_flags: row.control_flags,
        mana: row.mana,
    }
}
