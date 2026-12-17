//! Bounded history shared by staged turns and presentation snapshots.
//!
//! Only the front and back blocks can be short. A full block is never
//! extended again, so seeking to a cursor takes constant time even after
//! retention has advanced. A writer detaches only blocks it changes.

use super::{EffectRecord, MAX_RETAINED_EFFECTS};
use std::{
    collections::VecDeque,
    sync::{Arc, OnceLock},
};

const BLOCK: usize = 128;
const _: () = assert!(MAX_RETAINED_EFFECTS >= 2 * BLOCK);

pub(super) struct EffectWindow {
    blocks: VecDeque<Arc<VecDeque<EffectRecord>>>,
    len: usize,
    // Only the public contiguous slice API needs a flat copy.
    flat: OnceLock<Vec<EffectRecord>>,
}

impl Clone for EffectWindow {
    fn clone(&self) -> Self {
        Self {
            blocks: self.blocks.clone(),
            len: self.len,
            flat: OnceLock::new(),
        }
    }
}

impl FromIterator<EffectRecord> for EffectWindow {
    fn from_iter<I: IntoIterator<Item = EffectRecord>>(records: I) -> Self {
        let mut window = Self::new();
        for record in records {
            window.push(record);
        }
        window
    }
}

impl serde::Serialize for EffectWindow {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeSeq;
        let mut seq = serializer.serialize_seq(Some(self.len))?;
        for record in self.iter() {
            seq.serialize_element(record)?;
        }
        seq.end()
    }
}

impl EffectWindow {
    pub(super) const fn new() -> Self {
        Self {
            blocks: VecDeque::new(),
            len: 0,
            flat: OnceLock::new(),
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &EffectRecord> {
        self.blocks.iter().flat_map(|block| block.iter())
    }

    pub(super) fn as_slice(&self) -> &[EffectRecord] {
        if self.len == 0 {
            return &[];
        }
        if self.blocks.len() == 1
            && let (records, []) = self.blocks[0].as_slices()
        {
            return records;
        }
        self.flat.get_or_init(|| {
            let mut out = Vec::with_capacity(self.len);
            out.extend(self.iter().cloned());
            out
        })
    }

    pub(super) fn range(&self, offset: usize, count: usize) -> impl Iterator<Item = &EffectRecord> {
        debug_assert!(offset + count <= self.len);
        let first = self.blocks.front().map_or(0, |b| b.len());
        let (index, skip) = if offset <= first {
            (0, offset)
        } else {
            (1 + (offset - first) / BLOCK, (offset - first) % BLOCK)
        };
        self.blocks
            .range(index..)
            .flat_map(|b| b.iter())
            .skip(skip)
            .take(count)
    }

    pub(super) fn push(&mut self, record: EffectRecord) -> &mut EffectRecord {
        self.flat.take();
        if self.len == MAX_RETAINED_EFFECTS {
            if self.blocks[0].len() == 1 {
                self.blocks.pop_front();
            } else {
                Arc::make_mut(&mut self.blocks[0]).pop_front();
            }
        } else {
            self.len += 1;
        }
        if self.blocks.back().is_none_or(|block| block.len() == BLOCK) {
            self.blocks
                .push_back(Arc::new(VecDeque::with_capacity(BLOCK)));
        }
        let tail = Arc::make_mut(self.blocks.back_mut().expect("tail allocated above"));
        // Cloning a partial block can leave it with no spare capacity.
        tail.reserve_exact(BLOCK - tail.len());
        tail.push_back(record);
        tail.back_mut().expect("just appended")
    }

    pub(super) fn update_recent(
        &mut self,
        mut count: usize,
        mut edit: impl FnMut(&mut EffectRecord),
    ) {
        if count == 0 {
            return;
        }
        self.flat.take();
        for block in self.blocks.iter_mut().rev() {
            let take = count.min(block.len());
            let start = block.len() - take;
            for record in Arc::make_mut(block).range_mut(start..) {
                edit(record);
            }
            count -= take;
            if count == 0 {
                break;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn assert_bounded(&self) {
        assert!(self.len <= MAX_RETAINED_EFFECTS);
        assert!(self.blocks.len() <= MAX_RETAINED_EFFECTS.div_ceil(BLOCK) + 1);
        assert_eq!(self.blocks.iter().map(|b| b.len()).sum::<usize>(), self.len);
        assert!(self.blocks.iter().all(|b| b.capacity() <= BLOCK));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::journal::EffectJournal;

    #[test]
    fn publishing_a_partial_suffix_detaches_only_edited_blocks() {
        use crate::campaign::{
            journal::{EconomyEffect, Mc2DispatchEvent},
            source_arena::SourceEntityHandle,
        };

        let mut original = EffectJournal::new();
        for turn in 0..BLOCK * 2 + 1 {
            original.append_economy_dispatch(
                turn as u32,
                Mc2DispatchEvent::AuthoredGroupActivated {
                    pass: 1,
                    source_slot: 7,
                    group: 3,
                    authored_indices: vec![7, 8].into_boxed_slice(),
                },
                3,
                Some(EconomyEffect::CastleConstructionStarted {
                    castle: SourceEntityHandle {
                        source_slot: 7,
                        generation: 1,
                    },
                    owner_slot: 0,
                    stage: 1,
                }),
            );
        }
        let mut staged = original.clone();
        let receipt = staged.receipt();
        assert_eq!(staged.records(), original.records());
        let start = BLOCK * 2 - 2;
        staged.publish_economy_tick(start as u64, 9);
        assert!(Arc::ptr_eq(
            &staged.records.blocks[0],
            &original.records.blocks[0]
        ));
        assert_eq!(staged.receipt(), receipt);
        for (i, record) in staged.records().iter().enumerate() {
            assert_eq!(
                record.economy.as_ref().unwrap().tick,
                if i < start { 3 } else { 9 }
            );
        }
        assert!(
            original
                .records
                .iter()
                .all(|r| r.economy.as_ref().unwrap().tick == 3)
        );
    }

    #[test]
    fn borrowed_pages_and_snapshots_match_the_contiguous_format_after_expiry() {
        use crate::campaign::journal::EffectCursor;

        let mut journal = EffectJournal::new();
        for turn in 0..MAX_RETAINED_EFFECTS + 37 {
            journal.append_scene_change(turn as u32, turn as u8);
        }
        let expected: Vec<_> = (37..MAX_RETAINED_EFFECTS + 37)
            .map(|turn| {
                EffectRecord::new(
                    turn as u64,
                    turn as u32,
                    super::super::CampaignEffect::SceneChange { scene: turn as u8 },
                    None,
                )
            })
            .collect();
        for offset in [
            0,
            BLOCK - 38,
            BLOCK - 37,
            BLOCK - 36,
            2 * BLOCK,
            MAX_RETAINED_EFFECTS - 1,
            MAX_RETAINED_EFFECTS,
        ] {
            let cursor = EffectCursor {
                generation: 8,
                next_sequence: 37 + offset as u64,
            };
            for limit in [1, 4, BLOCK, BLOCK + 1, usize::MAX] {
                let end = offset.saturating_add(limit).min(expected.len());
                let page = journal.borrow_page(8, cursor, limit).unwrap();
                assert!(page.iter().eq(&expected[offset..end]));
                assert_eq!(page.next_cursor.next_sequence, 37 + end as u64);
                let owned = journal.page(8, cursor, limit).unwrap();
                assert_eq!(&*owned.records, &expected[offset..end]);
                assert_eq!(owned.next_cursor, page.next_cursor);
            }
        }
        #[derive(serde::Serialize)]
        struct Contiguous<'a> {
            first_sequence: u64,
            next_sequence: u64,
            records: &'a [EffectRecord],
        }
        let previous = Contiguous {
            first_sequence: 37,
            next_sequence: 37 + expected.len() as u64,
            records: &expected,
        };
        let bytes = serde_cbor::to_vec(&journal).unwrap();
        assert_eq!(bytes, serde_cbor::to_vec(&previous).unwrap());
        assert_eq!(
            serde_json::to_vec(&journal).unwrap(),
            serde_json::to_vec(&previous).unwrap()
        );
        let mut restored: EffectJournal = serde_cbor::from_slice(&bytes).unwrap();
        assert_eq!(restored, journal);
        assert_eq!(restored.receipt(), journal.receipt());
        assert!(journal.records.flat.get().is_none());
        restored.append_scene_change(42, 4);
        journal.append_scene_change(42, 4);
        assert_eq!(restored, journal);
        assert_eq!(restored.records(), journal.records());
    }

    #[test]
    fn staged_turns_share_untouched_blocks_and_expire_only_their_own_prefix() {
        for initial in [
            MAX_RETAINED_EFFECTS / 2 + 1,
            MAX_RETAINED_EFFECTS - 1,
            MAX_RETAINED_EFFECTS,
            MAX_RETAINED_EFFECTS + 1,
        ] {
            let mut original = EffectJournal::new();
            for turn in 0..initial {
                original.append_scene_change(turn as u32, 1);
            }
            let baseline = original.records().to_vec();
            let mut staged = original.clone();
            assert!(staged.records.flat.get().is_none());
            assert!(
                staged
                    .records
                    .blocks
                    .iter()
                    .zip(&original.records.blocks)
                    .all(|(a, b)| Arc::ptr_eq(a, b))
            );
            assert_eq!(staged.records(), baseline);
            staged.append_scene_change(initial as u32, 2);
            assert!(staged.records.flat.get().is_none());
            assert!(Arc::ptr_eq(
                &staged.records.blocks[1],
                &original.records.blocks[1]
            ));
            for turn in initial + 1..initial + MAX_RETAINED_EFFECTS * 4 {
                staged.append_scene_change(turn as u32, 2);
                assert_eq!(staged.records.len(), (turn + 1).min(MAX_RETAINED_EFFECTS));
                if turn % BLOCK == 0 {
                    staged.records.assert_bounded();
                }
            }
            assert_eq!(
                original.records.iter().cloned().collect::<Vec<_>>(),
                baseline
            );
            assert_eq!(original.records(), baseline);
        }
    }
}
