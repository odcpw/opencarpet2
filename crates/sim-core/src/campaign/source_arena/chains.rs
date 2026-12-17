//! Source-list snapshots and their mana projection over live arena records.

use crate::{
    Position,
    native_world::{EntitySnapshot, ArenaObjectKind, WorldObjectState},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SourceManaRow {
    pub(crate) source_slot: u16,
    pub(crate) position: Position,
    pub(crate) player_entity_index: u16,
    pub(crate) control_flags: u32,
    pub(crate) mana: i32,
    pub(crate) collision_yaw: i16,
    pub(crate) collision_pitch: i16,
    pub(crate) collision_roll: i16,
    pub(crate) collision_fov: i16,
}

/// An UpdateEntities head. Links live in the fixed raw records,
/// including inactive shadows of typed rows. NewEvent resets a reused
/// record's next_0; sub57F20 alone leaves its old successor intact.
#[derive(Clone, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct SourceSlotChain {
    slots: Vec<u16>,
    generations: BTreeMap<u16, u32>,
    epoch: u32,
}

impl SourceSlotChain {
    pub(super) fn capture_parts(
        economy: &WorldObjectState,
        entities: &mut [EntitySnapshot],
        slots: Vec<u16>,
    ) -> Self {
        let generations = slots
            .iter()
            .map(|&slot| (slot, economy.slot_generation(slot)))
            .collect();
        for (index, &slot) in slots.iter().enumerate() {
            let next = slots.get(index + 1).copied().unwrap_or(0);
            let row = &mut entities[usize::from(slot)];
            row.next_relation = Some(next);
            let encoded = row.next_relation.map_or(0, |slot| u32::from(slot) + 1);
            row.record[4..8].copy_from_slice(&encoded.to_le_bytes());
        }
        Self {
            slots,
            generations,
            epoch: economy.source_list_epoch(),
        }
    }

    pub(crate) fn slots(&self) -> &[u16] {
        &self.slots
    }

    pub(crate) fn current_slots(
        &self,
        economy: &WorldObjectState,
        entities: &[EntitySnapshot],
    ) -> Vec<u16> {
        self.follow_current_slots(economy, entities).0
    }

    pub(super) fn contains_captured(&self, slot: &u16) -> bool {
        self.generations.contains_key(slot)
    }

    pub(super) fn follow_current_slots(
        &self,
        economy: &WorldObjectState,
        entities: &[EntitySnapshot],
    ) -> (Vec<u16>, u16) {
        if self.epoch != economy.source_list_epoch() {
            return (Vec::new(), 0);
        }
        let mut current = self.slots.first().copied().unwrap_or(0);
        let mut visited = BTreeSet::new();
        let mut rows = Vec::new();
        while current != 0 && visited.insert(current) {
            let Some(raw) = entities.get(usize::from(current)) else {
                break;
            };
            rows.push(current);
            // NewEvent has already reset next_0 before projection retirement.
            current = if self.generations.get(&current) == Some(&economy.slot_generation(current)) {
                raw.next_relation.unwrap_or(0)
            } else {
                0
            };
        }
        (rows, current)
    }
}

/// The dword38523 list resolves mana payloads from their current owners.
#[derive(Clone, Debug, Default)]
pub(crate) struct SourceManaChain(SourceSlotChain);

impl SourceManaChain {
    pub(super) fn capture_parts(
        economy: &WorldObjectState,
        entities: &mut [EntitySnapshot],
        slots: Vec<u16>,
    ) -> Self {
        Self(SourceSlotChain::capture_parts(economy, entities, slots))
    }

    pub(crate) fn slots(&self) -> &[u16] {
        self.0.slots()
    }

    pub(crate) fn current_slots(
        &self,
        economy: &WorldObjectState,
        entities: &[EntitySnapshot],
    ) -> Vec<u16> {
        self.0.current_slots(economy, entities)
    }

    pub(crate) fn rows(
        &self,
        economy: &WorldObjectState,
        entities: &[EntitySnapshot],
    ) -> Vec<SourceManaRow> {
        let mut rows = Vec::new();
        for current in self.0.current_slots(economy, entities) {
            let raw = &entities[usize::from(current)];
            match economy.live_arena_kind(current) {
                Some(ArenaObjectKind::ManaSphere) => {
                    if let Some(sphere) = economy
                        .spheres()
                        .iter()
                        .find(|row| row.active && row.source_entity_index == current)
                    {
                        rows.push(SourceManaRow {
                            source_slot: current,
                            position: sphere.position,
                            player_entity_index: sphere.player_entity_index,
                            control_flags: sphere.control_flags,
                            mana: sphere.mana,
                            collision_yaw: sphere.collision_yaw,
                            collision_pitch: sphere.collision_pitch,
                            collision_roll: sphere.collision_roll,
                            collision_fov: sphere.collision_fov,
                        });
                    }
                }
                Some(_) => {}
                None if raw.model == 39 => rows.push(SourceManaRow {
                    source_slot: current,
                    position: raw.position,
                    player_entity_index: raw.source_player_entity_index(),
                    control_flags: raw.control_flags,
                    mana: raw.mana,
                    collision_yaw: raw.array_yaw(),
                    collision_pitch: raw.array_pitch(),
                    collision_roll: raw.array_roll(),
                    collision_fov: raw.array_fov(),
                }),
                None => {}
            }
        }
        rows
    }
}
