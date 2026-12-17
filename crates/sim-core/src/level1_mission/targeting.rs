//! Frozen source-list membership and linked traversal during an opening mission turn.

use super::{ENTITY_POOL_SIZE, Level1MissionState};
use crate::campaign::source_record::{SourceEntityView, collision_list_member};
use std::sync::Arc;

pub(super) const fn class_5_counts_toward_census(subtype: i16) -> bool {
    subtype < 12 || (subtype > 15 && subtype != 22)
}

pub(super) const fn class_5_model_list_member(
    active: bool,
    class: u8,
    model: u8,
    action: u8,
    life: i32,
    expected_model: u8,
) -> bool {
    active
        && class == 5
        && model == expected_model
        && life >= 0
        && !matches!(action, 180 | 232 | 234)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct TargetingSourceLists {
    pub(super) class_5_model_heads: [u16; 29],
    /// Pinned `dword_38519`: live class-3 rows.
    pub(super) players_head: u16,
    /// Pinned `dword_38523`: class-10 models 39, 40, and 57.
    class_10_auxiliary_head: u16,
    /// Pinned `dword_38527`: class-10 model 45 only.
    class_10_buildings_head: u16,
    /// Pinned `dword_38531`: every class-9 row.
    class_9_head: u16,
    /// Pinned `dword_38535`: class-10 models 42/67/78 and class-11 models 12/31.
    class_10_11_collision_head: u16,
    /// One shared per-record `next_0`, used by every frozen source list.
    pub(super) next: Box<[u16]>,
}

impl Default for TargetingSourceLists {
    fn default() -> Self {
        Self {
            class_5_model_heads: [0; 29],
            players_head: 0,
            class_10_auxiliary_head: 0,
            class_10_buildings_head: 0,
            class_9_head: 0,
            class_10_11_collision_head: 0,
            next: vec![0; ENTITY_POOL_SIZE].into_boxed_slice(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct TargetingSourceIter<'a> {
    next: &'a [u16],
    current: u16,
    remaining: usize,
}

impl Iterator for TargetingSourceIter<'_> {
    type Item = u16;

    fn next(&mut self) -> Option<Self::Item> {
        if self.current == 0 || self.remaining == 0 {
            return None;
        }
        let current = self.current;
        self.current = self.next[usize::from(current)];
        self.remaining -= 1;
        Some(current)
    }
}

impl TargetingSourceLists {
    pub(super) fn append(head: &mut u16, tail: &mut u16, next: &mut [u16], source_slot: u16) {
        if *tail == 0 {
            *head = source_slot;
        } else {
            next[usize::from(*tail)] = source_slot;
        }
        *tail = source_slot;
        next[usize::from(source_slot)] = 0;
    }

    fn iter_from(&self, head: u16) -> TargetingSourceIter<'_> {
        TargetingSourceIter {
            next: &self.next,
            current: head,
            remaining: ENTITY_POOL_SIZE,
        }
    }

    pub(super) fn players(&self) -> TargetingSourceIter<'_> {
        self.iter_from(self.players_head)
    }

    pub(super) fn class_5_model(&self, model: u8) -> TargetingSourceIter<'_> {
        self.iter_from(self.class_5_model_heads[usize::from(model)])
    }

    pub(super) fn class_10_auxiliary(&self) -> TargetingSourceIter<'_> {
        self.iter_from(self.class_10_auxiliary_head)
    }

    pub(super) fn class_10_buildings(&self) -> TargetingSourceIter<'_> {
        self.iter_from(self.class_10_buildings_head)
    }

    #[cfg(test)]
    pub(super) fn class_9(&self) -> TargetingSourceIter<'_> {
        self.iter_from(self.class_9_head)
    }

    pub(super) fn class_10_11_collision(&self) -> TargetingSourceIter<'_> {
        self.iter_from(self.class_10_11_collision_head)
    }

    pub(super) fn clear_heads(&mut self) {
        self.class_5_model_heads = [0; 29];
        self.players_head = 0;
        self.class_10_auxiliary_head = 0;
        self.class_10_buildings_head = 0;
        self.class_9_head = 0;
        self.class_10_11_collision_head = 0;
    }

    pub(super) fn all_heads(&self) -> [u16; 34] {
        let mut heads = [0_u16; 34];
        heads[..29].copy_from_slice(&self.class_5_model_heads);
        heads[29] = self.players_head;
        heads[30] = self.class_10_auxiliary_head;
        heads[31] = self.class_10_buildings_head;
        heads[32] = self.class_9_head;
        heads[33] = self.class_10_11_collision_head;
        heads
    }
}

impl Level1MissionState {
    pub(super) fn rebuild_targeting_source_lists(&mut self) {
        let views = self.complete_turn_start_source_views(&[]);
        self.arena.targeting = Self::targeting_source_lists_from_views(&views);
        self.targeting_source_views = Arc::new(views);
        self.targeting_imported_lists_sampled = true;
        self.targeting_snapshot_builds_this_turn =
            self.targeting_snapshot_builds_this_turn.saturating_add(1);
        debug_assert_eq!(self.targeting_snapshot_builds_this_turn, 1);
    }

    pub(super) fn targeting_source_lists_from_views(
        views: &[SourceEntityView],
    ) -> TargetingSourceLists {
        let mut lists = TargetingSourceLists::default();
        let mut class_5_model_tails = [0_u16; 29];
        let mut players_tail = 0_u16;
        let mut class_10_auxiliary_tail = 0_u16;
        let mut class_10_buildings_tail = 0_u16;
        let mut class_9_tail = 0_u16;
        let mut class_10_11_collision_tail = 0_u16;
        let mut source_order = views.iter().copied().collect::<Vec<_>>();
        source_order.sort_unstable_by_key(|view| view.source_entity_index);
        for view in source_order {
            if view.source_entity_index == 0 {
                continue;
            }
            match view.class {
                3 if view.life >= 0 => {
                    TargetingSourceLists::append(
                        &mut lists.players_head,
                        &mut players_tail,
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                5 if view.life >= 0
                    && !matches!(view.action, 180 | 232 | 234)
                    && usize::from(view.model) < lists.class_5_model_heads.len() =>
                {
                    let model = usize::from(view.model);
                    TargetingSourceLists::append(
                        &mut lists.class_5_model_heads[model],
                        &mut class_5_model_tails[model],
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                9 => {
                    TargetingSourceLists::append(
                        &mut lists.class_9_head,
                        &mut class_9_tail,
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                10 if matches!(view.model, 39 | 40 | 57) => {
                    TargetingSourceLists::append(
                        &mut lists.class_10_auxiliary_head,
                        &mut class_10_auxiliary_tail,
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                10 if view.model == 45 => {
                    TargetingSourceLists::append(
                        &mut lists.class_10_buildings_head,
                        &mut class_10_buildings_tail,
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                class if collision_list_member(class, view.model) => {
                    TargetingSourceLists::append(
                        &mut lists.class_10_11_collision_head,
                        &mut class_10_11_collision_tail,
                        &mut lists.next,
                        view.source_entity_index,
                    );
                }
                _ => {}
            }
        }
        lists
    }
}
