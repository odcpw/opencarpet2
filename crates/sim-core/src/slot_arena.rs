//! Game-independent slot allocation and generation-bound values.
//!
//! The owning world decides when its values are removed. The free stack is
//! LIFO, and reuse advances the address generation with wrapping arithmetic.

use std::collections::{BTreeMap, BTreeSet};

/// An address and the incarnation that occupied it when it was allocated.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SlotHandle {
    pub slot: u16,
    pub generation: u32,
}

/// Reusable addresses, their incarnation identities and per-slot values.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct SlotArena<T> {
    pub(crate) free_slots: Vec<u16>,
    pub(crate) slot_generations: BTreeMap<u16, u32>,
    pub(crate) values: BTreeMap<u16, T>,
}

impl<'de, T: serde::Deserialize<'de>> serde::Deserialize<'de> for SlotArena<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct StoredArena<T> {
            free_slots: Vec<u16>,
            slot_generations: BTreeMap<u16, u32>,
            values: BTreeMap<u16, T>,
        }
        let stored = <StoredArena<T> as serde::Deserialize>::deserialize(deserializer)?;
        let arena = Self {
            free_slots: stored.free_slots,
            slot_generations: stored.slot_generations,
            values: stored.values,
        };
        arena.validate().map_err(serde::de::Error::custom)?;
        Ok(arena)
    }
}

impl<T> SlotArena<T> {
    /// Validate without sorting: free-stack order controls the next allocation.
    pub fn validate(&self) -> Result<(), &'static str> {
        let free = self.free_slots.iter().copied().collect::<BTreeSet<_>>();
        if free.len() != self.free_slots.len() {
            return Err("slot arena free stack contains duplicates");
        }
        // The MC2 arena retains a reclaimed row's RNG in `values`, including
        // while that address is free; imported rows begin at generation zero
        // without an explicit entry. Neither case implies an invalid slot.
        Ok(())
    }
    /// Start with unique free addresses in exact LIFO stack order.
    /// Returns `None` if the same address appears more than once.
    #[must_use]
    pub fn from_free_stack(free_slots: Vec<u16>) -> Option<Self> {
        if free_slots.iter().copied().collect::<BTreeSet<_>>().len() != free_slots.len() {
            return None;
        }
        Some(Self {
            free_slots,
            slot_generations: BTreeMap::new(),
            values: BTreeMap::new(),
        })
    }

    /// Allocate a slot and store its value, returning its current identity.
    pub fn allocate(&mut self, value: T) -> Option<SlotHandle> {
        self.allocate_with(|_| value)
    }

    /// Construct a value using its assigned address and incarnation.
    pub fn allocate_with(&mut self, construct: impl FnOnce(SlotHandle) -> T) -> Option<SlotHandle> {
        let slot = self.pop_free()?;
        let handle = SlotHandle { slot, generation: self.advance_generation(slot) };
        self.values.insert(slot, construct(handle));
        Some(handle)
    }

    /// Return the value only while the handle identifies its current incarnation.
    #[must_use]
    pub fn get(&self, handle: SlotHandle) -> Option<&T> {
        (self.generation(handle.slot) == handle.generation)
            .then(|| self.values.get(&handle.slot))
            .flatten()
    }

    /// Mutably access a value only through its current incarnation.
    pub fn get_mut(&mut self, handle: SlotHandle) -> Option<&mut T> {
        if self.generation(handle.slot) != handle.generation {
            return None;
        }
        self.values.get_mut(&handle.slot)
    }

    /// Remove a current value and return its slot to the free stack.
    pub fn remove(&mut self, handle: SlotHandle) -> Option<T> {
        if self.generation(handle.slot) != handle.generation {
            return None;
        }
        let value = self.values.remove(&handle.slot)?;
        self.push_free(handle.slot);
        Some(value)
    }

    #[must_use]
    pub fn generation(&self, slot: u16) -> u32 {
        self.slot_generations
            .get(&slot)
            .copied()
            .unwrap_or_default()
    }

    #[must_use]
    pub fn free_slots(&self) -> &[u16] {
        &self.free_slots
    }

    pub(crate) fn pop_free(&mut self) -> Option<u16> {
        self.free_slots.pop()
    }

    /// Append a slot whose absence from the free stack was already checked.
    pub(crate) fn push_free(&mut self, slot: u16) {
        self.free_slots.push(slot);
    }

    pub(crate) fn advance_generation(&mut self, slot: u16) -> u32 {
        let generation = self.slot_generations.entry(slot).or_default();
        *generation = generation.wrapping_add(1);
        *generation
    }
}

#[cfg(test)]
mod tests {
    use super::SlotArena;

    #[test]
    fn stored_values_follow_lifo_reuse_and_incarnation() {
        assert!(SlotArena::<&str>::from_free_stack(vec![1, 1]).is_none());
        let mut slots = SlotArena::from_free_stack(vec![3, 2, 1]).unwrap();
        let first = slots.allocate("first").unwrap();
        let second = slots.allocate("second").unwrap();
        assert_eq!((first.slot, first.generation), (1, 1));
        assert_eq!((second.slot, second.generation), (2, 1));
        assert_eq!(slots.remove(first), Some("first"));
        assert_eq!(slots.get(first), None);
        let reused = slots.allocate("replacement").unwrap();
        assert_eq!((reused.slot, reused.generation), (1, 2));
        assert_eq!(slots.get(first), None);
        assert_eq!(slots.get(reused), Some(&"replacement"));
        assert_eq!(slots.get(second), Some(&"second"));
        *slots.get_mut(reused).unwrap() = "updated";
        assert_eq!(slots.get(reused), Some(&"updated"));
        assert_eq!(slots.free_slots(), &[3]);
    }

    #[test]
    fn snapshot_preserves_free_order_and_rejects_duplicate_slots() {
        let mut slots = SlotArena::from_free_stack(vec![3, 2, 1]).unwrap();
        let first = slots.allocate(17_u16).unwrap();
        assert_eq!(slots.remove(first), Some(17));
        let encoded = serde_json::to_vec(&slots).unwrap();
        let mut restored: SlotArena<u16> = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.free_slots(), &[3, 2, 1]);
        assert_eq!(restored.allocate(19).unwrap().generation, 2);
        let invalid = br#"{"free_slots":[3,3],"slot_generations":{},"values":{}}"#;
        assert!(serde_json::from_slice::<SlotArena<u16>>(invalid).is_err());
    }
}
