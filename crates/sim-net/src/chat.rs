//! Slot-based chat routing. Geometric visibility comes from the simulation.

use std::io;

use serde::{Deserialize, Serialize};

use crate::invalid;
use crate::protocol::{RosterEntry, check_slot};

pub const MAX_CHAT_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ChatScope {
    All,
    Team,
    Direct(u8),
    Geometric,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ChatFrame {
    pub sender_slot: u8,
    pub scope: ChatScope,
    pub text: String,
}

impl ChatFrame {
    pub(crate) fn validate(&self) -> io::Result<()> {
        check_slot(self.sender_slot)?;
        if let ChatScope::Direct(slot) = self.scope {
            check_slot(slot)?;
        }
        if self.text.trim().is_empty() || self.text.len() > MAX_CHAT_BYTES {
            return Err(invalid("empty or oversized chat message"));
        }
        Ok(())
    }

    /// # Errors
    /// Returns an error for invalid chat or a sender outside the active roster.
    pub fn recipients(
        &self,
        roster: &[RosterEntry],
        mut visible: impl FnMut(u8, u8) -> bool,
    ) -> io::Result<Vec<u8>> {
        self.validate()?;
        let sender = roster
            .iter()
            .find(|entry| entry.slot == self.sender_slot && entry.active)
            .ok_or_else(|| invalid("chat sender is not active"))?;
        let mut recipients: Vec<_> = roster
            .iter()
            .filter(|entry| entry.active && entry.slot != sender.slot)
            .filter(|entry| match self.scope {
                ChatScope::All => true,
                ChatScope::Team => entry.team_id == sender.team_id,
                ChatScope::Direct(slot) => entry.slot == slot,
                ChatScope::Geometric => visible(sender.slot, entry.slot),
            })
            .map(|entry| entry.slot)
            .collect();
        recipients.sort_unstable();
        Ok(recipients)
    }
}

/// Classic geometric chat bounds for distance and absolute angular separation.
#[must_use]
pub const fn in_geometric_range(distance: u32, angular_separation: u16) -> bool {
    distance < 5376 && angular_separation < 0x100
}
