//! Narrow source-cursor adapter for the standalone Dragon family.
use sim_definition::SemanticAudioEvent;
use super::{
    Actor, AuthoredMission, PLAYER, dragons::DragonVisit, firefly_children::Children,
    terrain::WorldTerrain,
};
use crate::{
    Position,
    goat::GoatPlayerTarget,
    native_world::creatures::dragon::{DragonPredecessor, DragonProjectileThreat},
    slot_arena::SlotHandle,
};

impl AuthoredMission {
    fn dragon_projectile_threats(&self) -> Vec<DragonProjectileThreat> {
        self.live
            .iter()
            .filter_map(|(&slot, &handle)| {
                let Actor::CreatureShot(shot) = self.slots.get(handle)? else {
                    return None;
                };
                Some(DragonProjectileThreat {
                    source_slot: slot,
                    target: shot.projectile.target_entity_index,
                    life: i32::from(shot.projectile.life_ticks),
                    flags: if shot.projectile.active { 0 } else { 0x400 },
                    yaw: shot.projectile.yaw,
                })
            })
            .collect()
    }

    fn current_dragon_predecessor(&self, slot: u16) -> Option<DragonPredecessor> {
        if let Some(row) = self.dragons.predecessor(slot) {
            return Some(row);
        }
        if slot == PLAYER {
            return Some(DragonPredecessor {
                class: 3,
                position: self.flight.position,
                yaw: Some(self.flight.yaw),
            });
        }
        let handle = *self.live.get(&slot)?;
        let actor = self.slots.get(handle)?;
        let position = self.actor_position(handle)?;
        let (class, yaw) = match actor {
            Actor::Goat(_) => (
                5,
                self.goats
                    .goats()
                    .iter()
                    .find(|row| row.entity_index == slot)?
                    .yaw,
            ),
            Actor::Bee(_) => (5, self.bees.0.get(&slot)?.yaw),
            Actor::Archer(_) => (5, self.archers.0.get(&slot)?.source.yaw),
            Actor::Firefly(_) => (5, self.fireflies.rows.get(&slot)?.source.yaw),
            Actor::Skeleton(_) => (5, self.skeletons.0.get(&slot)?.yaw),
            Actor::CaveCreature(_) => (5, self.cave_creatures.rows.get(&slot)?.yaw),
            Actor::Stone(_) => (2, 0),
            Actor::SecretPortal(_) => (2, 0),
            Actor::House(_) => (crate::house::HOUSE_CLASS, 0),
            Actor::CreatureShot(shot) => (9, shot.projectile.yaw),
            Actor::Fireball(shot) => (9, shot.flight.yaw),
            Actor::ArcherArrow(row) | Actor::SkeletonArrow(row) => (9, row.yaw),
            Actor::FireflySplash(row) => (row.source.source_class, 0),
            Actor::Effect(_, row, _) | Actor::SummonExpiryVisual(row) => (row.class, row.yaw),
            Actor::AreaEntry(_) => (11, 0),
            Actor::FireballPickup(_) => (15, 0),
            Actor::ManaSphere(_, row) => (10, row.yaw),
            Actor::Dragon(_) | Actor::DragonPart(_) => return None,
        };
        Some(DragonPredecessor {
            class,
            position,
            yaw: Some(yaw),
        })
    }

    pub(super) fn visit_authored_dragon(
        &mut self,
        handle: SlotHandle,
        frozen: &[u16],
        players: &[GoatPlayerTarget],
        sounds: &mut Vec<(SemanticAudioEvent, SlotHandle, Position)>,
    ) -> Result<DragonVisit, String> {
        let slot = handle.slot;
        if let Some(part) = self.dragons.parts.get(&slot) {
            let predecessor =
                if part.action == crate::native_world::creatures::dragon::DRAGON_KILL_ACTION {
                    // Action5 does not read the predecessor at all.
                    DragonPredecessor {
                        class: 0,
                        position: Position::default(),
                        yaw: None,
                    }
                } else {
                    self.current_dragon_predecessor(part.previous_entity_index)
                        .ok_or_else(|| format!("Dragon body {slot} has no current predecessor"))?
                };
            let world = WorldTerrain {
                planes: &self.world.terrain,
                predicted: &self.predicted,
            };
            return self.dragons.visit_part(slot, predecessor, &world);
        }
        let target_slot = self
            .dragons
            .roots
            .get(&slot)
            .ok_or("Dragon root is absent")?
            .source
            .word_0x96_150;
        let targets = self.archer_collision_targets();
        let target = targets
            .iter()
            .find(|row| row.target.source_slot == target_slot)
            .map(|row| GoatPlayerTarget {
                entity_index: row.target.source_slot,
                position: row.target.position,
                control_flags: row.control_flags,
            });
        let threats = self.dragon_projectile_threats();
        let active_players = if self.player_life >= 0 { players } else { &[] };
        let world = WorldTerrain {
            planes: &self.world.terrain,
            predicted: &self.predicted,
        };
        let visit = self.dragons.visit_root(
            slot,
            &world,
            active_players,
            target,
            frozen,
            &self.map_chains,
            &threats,
        )?;
        if let Some(launch) = visit.fireball {
            let allocated = Children {
                slots: &mut self.slots,
                live: &mut self.live,
                map: &mut self.map_chains,
                rng: self.source_global_rng,
            }
            .launch_dragon(launch);
            if allocated.is_some() {
                if launch.target_entity_index == PLAYER {
                    self.flight.music_countdown = 100;
                }
                sounds.push((
                    SemanticAudioEvent::DragonAttack,
                    handle,
                    launch.constructor_position,
                ));
            }
        }
        if visit.attack_tail_due {
            let threats = self.dragon_projectile_threats();
            let world = WorldTerrain {
                planes: &self.world.terrain,
                predicted: &self.predicted,
            };
            self.dragons
                .finish_attack(slot, &world, &self.map_chains, &threats)?;
        }
        Ok(visit)
    }
}
