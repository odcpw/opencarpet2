//! Economy actor damage mailboxes and ordered damage consequences.

#[cfg(test)]
use super::test_support::{CASTLE_DAMAGE_TRACE, CastleDamageReceipt};
use crate::native_world::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Class10Model0Step {
    pub live: bool,
    pub first_impact: bool,
    pub damage_pulse: bool,
    pub owner_entity_index: u16,
    pub payload: u16,
    pub position: Position,
}

impl WorldObjectState {
    pub fn submit_damage(&mut self, target_slot: u16, damage: i32, attacker: u16) -> bool {
        if damage <= 0 || attacker == 0 {
            return false;
        }
        let damage = if self.debug_damage_owner == Some(attacker) && target_slot != attacker {
            crate::debug_cheats::LETHAL_DAMAGE
        } else { damage };
        if let Some(auxiliary) = self.castle_defenders.iter_mut().find(|child| {
            child.active
                && child.life >= 0
                && child.source_entity_index == target_slot
                && !matches!(child.action, 124 | 125)
        }) {
            crate::combat::actors::DamageMailboxMut::new(
                &mut auxiliary.pending_damage,
                &mut auxiliary.pending_attacker_entity_index,
            )
            .submit(
                damage,
                attacker,
                crate::combat::actors::DamageWriter::Ordinary,
            );
            return true;
        }
        if let Some(carrier) = self.carriers.iter_mut().find(|carrier| {
            carrier.active && carrier.life >= 0 && carrier.source_entity_index == target_slot
        }) {
            crate::combat::actors::DamageMailboxMut::new(
                &mut carrier.pending_damage,
                &mut carrier.pending_attacker_entity_index,
            )
            .submit(
                damage,
                attacker,
                crate::combat::actors::DamageWriter::Ordinary,
            );
            return true;
        }
        if let Some(castle) = self
            .castle_at_mut(target_slot)
            .filter(|castle| castle.life >= 0)
        {
            crate::combat::actors::DamageMailboxMut::new(
                &mut castle.pending_damage,
                &mut castle.pending_attacker_entity_index,
            )
            .submit(
                damage,
                attacker,
                crate::combat::actors::DamageWriter::Ordinary,
            );
            return true;
        }
        false
    }

    pub fn resolve_damage(&mut self, target_slot: u16) -> Option<bool> {
        if let Some(carrier) = self
            .carriers
            .iter_mut()
            .find(|carrier| carrier.active && carrier.source_entity_index == target_slot)
        {
            let damage = carrier.pending_damage;
            let attacker = carrier.pending_attacker_entity_index;
            if attacker == 0 {
                return None;
            }
            carrier.life = carrier.life.wrapping_sub(damage);
            carrier.pending_damage = 0;
            carrier.pending_attacker_entity_index = 0;
            let lethal = carrier.life < 0;
            if lethal {
                carrier.active = false;
            }
            self.events.push(EconomyEvent::DamageApplied {
                target_entity_index: target_slot,
                attacker_entity_index: attacker,
                damage,
                lethal,
            });
            return Some(lethal);
        }
        let local_owner = self.local_player_entity_index;
        #[cfg(test)]
        let target = crate::campaign::source_arena::SourceEntityHandle {
            source_slot: target_slot,
            generation: self.slot_generation(target_slot),
        };
        let castle = self.castle_at_mut(target_slot)?;
        let damage = castle.pending_damage;
        let attacker = castle.pending_attacker_entity_index;
        if attacker == 0 {
            return None;
        }
        #[cfg(test)]
        let life_before = castle.life;
        castle.life = castle.life.wrapping_sub(damage);
        castle.pending_attacker_entity_index = 0;
        let lethal = castle.life < 0;
        if lethal {
            castle.killer_entity_index = attacker;
        } else {
            castle.pending_damage = 0;
            // sub_609E0 clears nonlethal damage independently of the
            // separate word80 upgrade mailbox.
        }
        #[cfg(test)]
        let (life_after, mailbox_after) = (
            castle.life,
            (castle.pending_damage, castle.pending_attacker_entity_index),
        );
        if !lethal && castle.source_id_entity_index == local_owner {
            self.player_castle_aux_flags = 4;
        }
        #[cfg(test)]
        let receipt = CastleDamageReceipt {
            target,
            mailbox_before: (damage, attacker),
            mailbox_after,
            life_before,
            life_after,
            event_cursor: self.events.len(),
        };
        self.events.push(EconomyEvent::DamageApplied {
            target_entity_index: target_slot,
            attacker_entity_index: attacker,
            damage,
            lethal,
        });
        #[cfg(test)]
        CASTLE_DAMAGE_TRACE.with(|trace| {
            if let Some((wanted, rows)) = trace.borrow_mut().as_mut()
                && *wanted == target
                && rows.len() < 64
            {
                rows.push(receipt);
            }
        });
        Some(lethal)
    }
}
