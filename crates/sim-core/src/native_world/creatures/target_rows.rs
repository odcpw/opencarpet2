//! A callback may overlay raw rows, then follow pointers into the same target
//! list. Index the first occurrence of each address until the final sort.
//! Never carry an index or a projected actor across callbacks.
pub(super) struct TargetRows<T> {
    rows: Vec<T>,
    first: Vec<usize>,
}

impl<T> TargetRows<T> {
    pub(super) fn new(rows: Vec<T>, slot: impl Fn(&T) -> u16) -> Self {
        let mut first = Vec::new();
        for (index, row) in rows.iter().enumerate() {
            let key = usize::from(slot(row));
            if key >= first.len() {
                first.resize(key + 1, usize::MAX);
            }
            first[key] = first[key].min(index);
        }
        Self { rows, first }
    }

    pub(super) fn entry(&mut self, slot: u16, create: impl FnOnce() -> T) -> &mut T {
        let key = usize::from(slot);
        if key >= self.first.len() {
            self.first.resize(key + 1, usize::MAX);
        }
        let index = &mut self.first[key];
        if *index == usize::MAX {
            *index = self.rows.len();
            self.rows.push(create());
        }
        &mut self.rows[*index]
    }

    pub(super) fn into_rows(self) -> Vec<T> {
        self.rows
    }
}

#[cfg(test)]
#[test]
fn overlays_update_first_match_and_append_each_missing_address_once() {
    let mut rows = TargetRows::new(vec![(7, 1), (0, 2), (7, 3)], |row| row.0);
    for slot in [0, 7, u16::MAX, 4, 4, u16::MAX] {
        rows.entry(slot, || (slot, 0)).1 += 1;
    }
    assert_eq!(
        rows.into_rows(),
        [(7, 2), (0, 3), (7, 3), (u16::MAX, 2), (4, 2)]
    );
}

/// Dense, callback-local storage for fixed arena addresses. Iteration is
/// always in numeric order, even for carriers inserted out of order.
#[derive(Default)]
pub(super) struct SlotTable<T>(Vec<T>);

impl<T: Default> SlotTable<T> {
    pub(super) fn at(&mut self, slot: u16) -> &mut T {
        let index = usize::from(slot);
        if self.0.len() <= index {
            self.0.resize_with(index + 1, T::default);
        }
        &mut self.0[index]
    }

    pub(super) fn into_slots(self) -> impl Iterator<Item = (u16, T)> {
        self.0
            .into_iter()
            .enumerate()
            .map(|(i, row)| (i as u16, row))
    }
}

impl<T> SlotTable<Option<T>> {
    pub(super) fn insert(&mut self, slot: u16, value: T) {
        *self.at(slot) = Some(value);
    }

    pub(super) fn into_values(self) -> impl Iterator<Item = T> {
        self.0.into_iter().flatten()
    }
}
