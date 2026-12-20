//! Castle BUILD and MSPRD terrain callbacks in source order.

#[cfg(test)]
use super::test_support::{CASTLE_BURIAL_TRACE, CastleBurialReceipt};
use crate::native_world::*;

impl crate::campaign::source_arena::SourceArena {
    /// The actual 37BC0 owner needs both fixed source rows and the actor
    /// domains: every BUILD cell can bury an actor before changing terrain.
    pub(crate) fn step_castle_build_source(
        &mut self,
        source_slot: u16,
        terrain: &mut SessionTerrain,
        mut actors: Option<area_damage::ActorDomains<'_>>,
    ) -> std::result::Result<Option<bool>, String> {
        let Some(child_index) = self.objects.castle_children.iter().position(|child| {
            child.active
                && child.source_entity_index == source_slot
                && (child.source_class, child.model, child.action) == (10, 42, 44)
        }) else {
            return Ok(None);
        };
        let child = self.objects.castle_children[child_index];
        if child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0 {
            return Ok(Some(true));
        }
        let Some(parent) = self.objects.castle_at(child.parent_entity_index).copied() else {
            self.objects.castle_children[child_index].source_byte_3e =
                child.source_byte_3e.wrapping_add(1);
            return Ok(Some(true));
        };
        let Some(stages) = (1..=child.cave_collision_cooldown)
            .map(|stage| self.objects.castle_stage_footprints.get(&stage).cloned())
            .collect::<Option<Vec<_>>>()
            .filter(|stages| !stages.is_empty())
        else {
            self.objects.castle_children[child_index].source_byte_3e =
                child.source_byte_3e.wrapping_add(1);
            return Ok(Some(true));
        };
        let mut clock = child.source_dword_10;
        if child.control_flags & CASTLE_CONSTRUCTION_INITIALIZED_BIT == 0 {
            clock = 19;
            self.objects.castle_children[child_index].control_flags |=
                CASTLE_CONSTRUCTION_INITIALIZED_BIT;
        }
        let live = if clock <= 0 {
            clock = clock.wrapping_add(1);
            self.objects.castle_children[child_index].source_dword_10 = clock;
            clock != 0
                || self
                    .objects
                    .complete_castle_construction(parent.source_entity_index, terrain)
        } else {
            clock = clock.wrapping_sub(1);
            if clock == 0 {
                clock = if child.source_byte_3b != 0 { -25 } else { -1 };
            } else if parent.source_word_30 == 0 {
                terrain.apply_castle_construction(
                    child.position,
                    i16::try_from(clock).map_err(|_| "37BC0 BUILD timer exceeds i16")?,
                    &stages,
                    |_stage, x, y| {
                        if child.control_flags & 0x0001_0000 != 0 {
                            #[cfg(test)]
                            let watched = CASTLE_BURIAL_TRACE.with(|trace| {
                                let trace = trace.borrow();
                                let (handle, _) = trace.as_ref()?;
                                let raw = self.entities.get(usize::from(handle.source_slot))?;
                                (self.handle(handle.source_slot) == Some(*handle)
                                    && self.objects.map_chains.tile_of(handle.source_slot)
                                        == (u16::from(y) << 8 | u16::from(x)))
                                .then_some((*handle, raw.control_flags))
                            });
                            crate::world::terrain::disasters::mc2::burial::cell(
                                self,
                                actors.as_mut().map(area_damage::ActorDomains::reborrow),
                                x,
                                y,
                                child.id_entity_index,
                            )?;
                            #[cfg(test)]
                            if let Some((watched, flags_before)) = watched
                                && let Some(handle) = self.handle(source_slot)
                            {
                                let flags_after =
                                    self.entities[usize::from(watched.source_slot)].control_flags;
                                CASTLE_BURIAL_TRACE.with(|trace| {
                                    if let Some((_, rows)) = trace.borrow_mut().as_mut() {
                                        rows.push(CastleBurialReceipt {
                                            child: handle,
                                            watched,
                                            stage: _stage,
                                            cell: (x, y),
                                            owner: child.id_entity_index,
                                            flags_before,
                                            flags_after,
                                        });
                                    }
                                });
                            }
                        }
                        Ok(())
                    },
                )?;
            }
            self.objects.castle_children[child_index].source_dword_10 = clock;
            true
        };
        if let Some(child) = self.objects.castle_children.get_mut(child_index) {
            child.source_byte_3e = child.source_byte_3e.wrapping_add(1);
        }
        Ok(Some(live))
    }
}

/// Pinned `MSPRD0-0.TAB` half-dimensions used by model 41/action 43's
/// `sub_377F0` callback at VGA selector 1.  Model 42/action 44 does not use
/// this table: its source callback is 37BC0 and consumes DATA_BUILD00.
pub(super) const CASTLE_MODEL41_MSPRD_RECTS: [(u8, u8); 8] = [
    (0, 0),
    (16, 11),
    (16, 11),
    (16, 9),
    (16, 9),
    (16, 11),
    (1, 0),
    (1, 0),
];
pub(super) const CASTLE_CONSTRUCTION_INITIALIZED_BIT: u32 = 0x2;

pub(super) fn castle_model41_msprd_rect(stage: u8) -> Option<(u8, u8)> {
    (1..=7)
        .contains(&stage)
        .then(|| CASTLE_MODEL41_MSPRD_RECTS[usize::from(stage)])
}

pub(super) fn castle_construction_height_from_square(
    planes: &TerrainPlanes,
    x: u8,
    y: u8,
    width: u8,
    height: u8,
) -> i16 {
    let right = x.wrapping_add(width);
    let bottom = y.wrapping_add(height);
    (i16::from(planes.ground_heights[terrain_index(x, y)])
        + i16::from(planes.ground_heights[terrain_index(right, y)])
        + i16::from(planes.ground_heights[terrain_index(right, bottom)])
        + i16::from(planes.ground_heights[terrain_index(x, bottom)]))
        >> 2
}

impl WorldObjectState {
    /// Source `sub_377F0` for model 41/action 43.  This is intentionally kept
    /// separate from 37BC0: its timer and MSPRD geometry are not BUILD data.
    pub(crate) fn step_castle_msprd_child(
        &mut self,
        child_index: usize,
        terrain: &mut SessionTerrain,
    ) -> bool {
        let child = self.castle_children[child_index];
        let Some(parent) = self.castle_at(child.parent_entity_index).copied() else {
            return true;
        };
        let Some((width, height)) = castle_model41_msprd_rect(child.cave_collision_cooldown)
        else {
            return true;
        };
        let center_x = child.position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = child.position.y.wrapping_add(128).to_be_bytes()[0];
        let start_x = center_x.wrapping_sub(width / 2);
        let start_y = center_y.wrapping_sub(height / 2);

        if child.control_flags & CASTLE_CONSTRUCTION_INITIALIZED_BIT == 0 {
            let initial_height = child.position.z >> 5;
            let target_height = castle_construction_height_from_square(
                &terrain.planes,
                start_x.wrapping_sub(1),
                start_y.wrapping_sub(1),
                width.wrapping_add(2),
                height.wrapping_add(2),
            )
            .min(220);
            let child = &mut self.castle_children[child_index];
            child.source_word_2e = initial_height;
            child.source_dword_10 = if initial_height == target_height {
                0
            } else {
                10
            };
            child.construction_target_height = target_height;
            child.control_flags |= CASTLE_CONSTRUCTION_INITIALIZED_BIT;
            return true;
        }

        let clock = child.source_dword_10;
        if parent.source_word_30 == 0 && clock != 0 {
            let step = (i32::from(child.construction_target_height)
                - i32::from(child.source_word_2e))
                / clock;
            let step = i16::try_from(step).expect("Castle construction step fits i16");
            let next_height = child.source_word_2e.wrapping_add(step);
            let mut terrain_touched = false;
            if clock > 0 {
                terrain_touched = true;
                for row in 0..height {
                    for column in 0..width {
                        let index =
                            terrain_index(start_x.wrapping_add(column), start_y.wrapping_add(row));
                        terrain.planes.ground_heights[index] =
                            terrain.planes.ground_heights[index].wrapping_add(step as u8);
                        if clock == 1 {
                            let mut angle = terrain.planes.angles[index];
                            if angle & 0x80 != 0 {
                                angle &= !0x80;
                                if terrain.map_type == MapType::Day {
                                    angle |= 0x08;
                                }
                                terrain.planes.angles[index] = angle;
                            }
                        }
                    }
                }
            } else if clock == -1 && terrain.map_type == MapType::Day {
                for row in 0..height {
                    for column in 0..width {
                        let index =
                            terrain_index(start_x.wrapping_add(column), start_y.wrapping_add(row));
                        let angle = &mut terrain.planes.angles[index];
                        if *angle & 0x08 != 0 {
                            *angle = (*angle | 0x80) & !0x08;
                            terrain_touched = true;
                        }
                    }
                }
            }
            let next_clock = if clock == 1 {
                -10
            } else if clock == -1 {
                0
            } else if clock < 0 {
                clock + 1
            } else {
                clock - 1
            };
            let child = &mut self.castle_children[child_index];
            child.source_word_2e = next_height;
            child.source_dword_10 = next_clock;
            if terrain_touched {
                terrain.mutation_sequence = terrain.mutation_sequence.wrapping_add(1);
            }
            return true;
        }

        self.complete_castle_msprd_child(parent.source_entity_index, child, width, height, terrain);
        true
    }

    pub(crate) fn complete_castle_msprd_child(
        &mut self,
        parent_slot: u16,
        child: CastleChild,
        width: u8,
        height: u8,
        terrain: &mut SessionTerrain,
    ) {
        if let Some(parent) = self.castle_entry_mut(parent_slot) {
            parent.source_word_2e = 2;
            parent.anchor_position.z = child.source_word_2e.saturating_mul(32);
        }
        let center_x = child.position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = child.position.y.wrapping_add(128).to_be_bytes()[0];
        let left = center_x.wrapping_sub(width / 2).wrapping_sub(3);
        let top = center_y.wrapping_sub(height / 2);
        for row in 0..height.saturating_sub(1) {
            for offset in 0..4 {
                smooth_building_height(
                    &mut terrain.planes,
                    left.wrapping_add(offset),
                    top.wrapping_add(row),
                    terrain.map_type,
                );
                smooth_building_height(
                    &mut terrain.planes,
                    center_x.wrapping_add(width / 2).wrapping_add(offset),
                    top.wrapping_add(row),
                    terrain.map_type,
                );
            }
        }
        for column in 0..width.saturating_add(6) {
            for offset in 0..4 {
                smooth_building_height(
                    &mut terrain.planes,
                    left.wrapping_add(column),
                    top.wrapping_sub(3).wrapping_add(offset),
                    terrain.map_type,
                );
                smooth_building_height(
                    &mut terrain.planes,
                    left.wrapping_add(column),
                    top.wrapping_add(height.saturating_sub(1))
                        .wrapping_add(offset),
                    terrain.map_type,
                );
            }
        }
        if let Some(child) = self
            .castle_children
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        {
            child.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        }
    }
}
