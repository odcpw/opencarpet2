use crate::native_world::EconomyEvent;

/// Progress through the retained economy log during the current outer turn.
/// Pre-mutation sounds mark their absolute log indices until the bridge consumes them.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct EconomyPublication {
    cursor: usize,
    published_sounds: Vec<usize>,
}

impl EconomyPublication {
    pub(crate) const fn starting_at(cursor: usize) -> Self {
        Self {
            cursor,
            published_sounds: Vec::new(),
        }
    }

    pub(crate) fn reset(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.published_sounds.clear();
    }

    pub(crate) fn mark_sound(&mut self, index: usize) {
        self.published_sounds.push(index);
    }

    pub(crate) fn mark_sounds(&mut self, indices: impl IntoIterator<Item = usize>) {
        self.published_sounds.extend(indices);
    }

    /// Snapshot the source range before callbacks may mutate the live log.
    pub(crate) fn pending(
        &mut self,
        events: &[EconomyEvent],
    ) -> (usize, Vec<EconomyEvent>) {
        let start = self.cursor.min(events.len());
        self.cursor = events.len();
        (start, events[start..].to_vec())
    }

    pub(crate) fn is_published(&self, index: usize) -> bool {
        self.published_sounds.contains(&index)
    }

    pub(crate) fn finish(&mut self, end: usize) {
        self.published_sounds.retain(|&index| index >= end);
    }
}
