//! The current tick's input barrier. Only an acknowledged batch advances it.

use std::io;

use sim_session::TurnBatch;

use crate::invalid;
use crate::protocol::{
    CommandFrame, RosterEntry, TurnBatchFrame, active_mask, command_mask, slot_bit,
};

#[derive(Debug)]
pub struct Coordinator {
    tick: u64,
    active: u8,
    pending: TurnBatch<sim_input::PlayerCommand>,
}

impl Coordinator {
    #[must_use]
    pub fn new(tick: u64, roster: &[RosterEntry]) -> Self {
        Self {
            tick,
            active: active_mask(roster),
            pending: TurnBatch::default(),
        }
    }

    #[must_use]
    pub fn next_tick(&self) -> u64 {
        self.tick
    }

    /// Stores input for the current tick. An identical retry is idempotent.
    ///
    /// # Errors
    /// Returns an error for a wrong tick, an inactive slot, or changed input.
    pub fn submit(&mut self, frame: CommandFrame) -> io::Result<()> {
        if frame.tick != self.tick || self.active & slot_bit(frame.slot) == 0 {
            return Err(invalid("input has wrong tick or inactive slot"));
        }
        let slot = &mut self.pending.commands[usize::from(frame.slot)];
        if slot.is_some_and(|existing| existing != frame.command) {
            return Err(invalid("conflicting input for a submitted slot"));
        }
        *slot = Some(frame.command);
        Ok(())
    }

    pub(crate) fn drop_slot(&mut self, slot: u8) {
        self.active &= !slot_bit(slot);
        if let Some(command) = self.pending.commands.get_mut(usize::from(slot)) {
            *command = None;
        }
    }

    pub(crate) fn pending(&self) -> impl Iterator<Item = CommandFrame> + '_ {
        self.pending.iter().map(|(slot, command)| CommandFrame {
            tick: self.tick,
            slot: u8::try_from(slot).expect("supported slot fits in a byte"),
            command: *command,
        })
    }

    #[must_use]
    pub fn ready_batch(&self) -> Option<TurnBatchFrame> {
        (self.active != 0 && command_mask(&self.pending) == self.active).then(|| TurnBatchFrame {
            tick: self.tick,
            batch: self.pending.clone(),
            digest: None,
        })
    }

    /// # Errors
    /// Returns an error unless the committed turn matches the complete barrier.
    pub fn commit(&mut self, frame: &TurnBatchFrame) -> io::Result<()> {
        if frame.tick != self.tick || self.ready_batch().is_none() || frame.batch != self.pending {
            return Err(invalid("committed turn differs from the barrier"));
        }
        self.tick = self
            .tick
            .checked_add(1)
            .ok_or_else(|| invalid("tick counter exhausted"))?;
        self.pending = TurnBatch::default();
        Ok(())
    }
}

/// The lowest remaining active slot, preserving holes in the roster.
#[must_use]
pub fn successor(roster: &[RosterEntry], departing: u8) -> Option<u8> {
    roster
        .iter()
        .filter(|entry| entry.active && entry.slot != departing)
        .map(|entry| entry.slot)
        .min()
}
