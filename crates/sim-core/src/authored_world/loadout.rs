//! Player-owned spell slots. The replay records the selected menu slot and tier.
use crate::{
    PlayerCommand, game_definition::DefinitionFireballBinding, slot_arena::SlotHandle,
    spell_activation,
};
use sha2::{Digest, Sha256};
use sim_definition::{
    GameDefinition,
    authored_world::{InitialSpell, validate_initial_loadout},
    level_definition::{FIREBALL_PROPERTIES, SpellKind, SpellPowers},
};
use sim_session::{
    GameCommand, RuntimeActorId, SpellAssignmentHand, SpellAvailability, SpellHand, SpellMarkHand,
    SpellObservation,
};

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const BOTH: u8 = LEFT | RIGHT;
const ASSIGN_LEFT: i8 = 31;
const ASSIGN_RIGHT: i8 = 32;
const MARK: i8 = 38;
const SELECT: i8 = 40;

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
struct SpellSlot {
    slot: u8,
    tier: u8,
    unlocked: u8,
    hands: u8,
    mark: SpellMarkHand,
    holder: Option<RuntimeActorId>,
}

#[derive(Debug, Clone, Copy)]
struct SpellEntry {
    kind: SpellKind,
    slot: SpellSlot,
}

/// The live menu is keyed by spell identity. Family state remains with its
/// holder rather than being duplicated in the menu slot.
#[derive(Debug)]
pub(super) struct AuthoredLoadout {
    entries: Vec<SpellEntry>,
    selected: SpellKind,
    cost_override: Option<i32>,
    powers: SpellPowers,
    fireball: super::fireball::FireballHolder,
    heal: Option<super::support::HealState>,
}

// Keep the original saved-world representation byte-for-byte compatible.
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedLoadout {
    fireball: Option<SpellSlot>,
    cost_override: Option<i32>,
    cooldown: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    heal: Option<SpellSlot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    heal_state: Option<super::support::HealState>,
    #[serde(default, skip_serializing_if = "is_false")]
    selected_heal: bool,
    #[serde(default, skip_serializing_if = "SpellPowers::is_empty")]
    powers: SpellPowers,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl serde::Serialize for AuthoredLoadout {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde::Serialize::serialize(
            &SavedLoadout {
                fireball: self.slot(SpellKind::Fireball).copied(),
                cost_override: self.cost_override,
                cooldown: self.fireball.cooldown,
                heal: self.slot(SpellKind::Heal).copied(),
                heal_state: self.heal,
                selected_heal: self.selected == SpellKind::Heal,
                powers: self.powers.clone(),
            },
            serializer,
        )
    }
}

impl<'de> serde::Deserialize<'de> for AuthoredLoadout {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = <SavedLoadout as serde::Deserialize>::deserialize(deserializer)?;
        let entries = [
            (SpellKind::Fireball, saved.fireball),
            (SpellKind::Heal, saved.heal),
        ]
        .into_iter()
        .filter_map(|(kind, slot)| slot.map(|slot| SpellEntry { kind, slot }))
        .collect();
        Ok(Self {
            entries,
            selected: if saved.selected_heal {
                SpellKind::Heal
            } else {
                SpellKind::Fireball
            },
            cost_override: saved.cost_override,
            powers: saved.powers,
            fireball: super::fireball::FireballHolder {
                cooldown: saved.cooldown,
            },
            heal: saved.heal_state,
        })
    }
}

impl AuthoredLoadout {
    fn slot(&self, kind: SpellKind) -> Option<&SpellSlot> {
        self.entries
            .iter()
            .find(|entry| entry.kind == kind)
            .map(|entry| &entry.slot)
    }

    fn slot_mut(&mut self, kind: SpellKind) -> Option<&mut SpellSlot> {
        self.entries
            .iter_mut()
            .find(|entry| entry.kind == kind)
            .map(|entry| &mut entry.slot)
    }

    pub(super) fn validate_saved(&self, admitted: &Self) -> Result<(), String> {
        let saved_heal = self.slot(SpellKind::Heal).copied();
        let admitted_heal = admitted.slot(SpellKind::Heal).copied();
        if self.cost_override != admitted.cost_override
            || self.powers != admitted.powers
            || self.entries.iter().any(|entry| {
                let slot = entry.slot;
                slot.slot >= 26
                    || slot.unlocked > 2
                    || slot.tier > slot.unlocked
                    || slot.hands & !BOTH != 0
            })
            || saved_heal.is_some() != admitted_heal.is_some()
            || saved_heal.is_some() != self.heal.is_some()
            || saved_heal.zip(admitted_heal).is_some_and(|(saved, rules)| {
                saved.slot != rules.slot || saved.unlocked != rules.unlocked
            })
            || saved_heal
                .zip(self.heal)
                .is_some_and(|(slot, state)| !state.valid(slot.tier, slot.unlocked))
            || (self.selected == SpellKind::Heal && saved_heal.is_none())
        {
            return Err("saved spell loadout differs from its admitted rules".into());
        }
        Ok(())
    }

    pub fn new(definition: &GameDefinition, rows: &[InitialSpell]) -> Result<Self, String> {
        validate_initial_loadout(rows).map_err(|error| error.to_string())?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(SpellEntry {
                kind: row.spell,
                slot: SpellSlot {
                    slot: row.slot,
                    tier: row.tier,
                    unlocked: row.tier,
                    hands: if rows.len() == 1 {
                        BOTH
                    } else if row.spell == SpellKind::Fireball {
                        LEFT
                    } else {
                        RIGHT
                    },
                    mark: SpellMarkHand::None,
                    holder: None,
                },
            });
        }
        // Preserve historic traversal order independent of publication order.
        entries.sort_by_key(|entry| entry.kind);
        let has_fireball = entries
            .iter()
            .any(|entry| entry.kind == SpellKind::Fireball);
        let has_heal = entries.iter().any(|entry| entry.kind == SpellKind::Heal);
        Ok(Self {
            entries,
            selected: if !has_fireball && has_heal {
                SpellKind::Heal
            } else {
                SpellKind::Fireball
            },
            cost_override: DefinitionFireballBinding::from_definition(definition)
                .map_err(|error| error.to_string())?
                .map(|binding| binding.mana_cost()),
            powers: definition.level_definition().map_or_else(
                SpellPowers::default, |level| level.spell_powers().clone(),
            ),
            fireball: super::fireball::FireballHolder::default(),
            heal: has_heal.then(Default::default),
        })
    }

    pub fn acquire_fireball(&mut self, tier: u8, handle: SlotHandle) -> bool {
        if tier > 2 {
            return false;
        }
        if let Some(slot) = self.slot_mut(SpellKind::Fireball) {
            if tier <= slot.unlocked {
                return false;
            }
            slot.unlocked = tier;
            slot.tier = tier;
        } else {
            let slot = if self.entries.iter().any(|entry| entry.slot.slot == 0) {
                1
            } else {
                0
            };
            for entry in &mut self.entries {
                entry.slot.hands &= !LEFT;
            }
            self.entries.push(SpellEntry {
                kind: SpellKind::Fireball,
                slot: SpellSlot {
                    slot,
                    tier,
                    unlocked: tier,
                    hands: LEFT,
                    mark: SpellMarkHand::Left,
                    holder: Some(RuntimeActorId(
                        (u64::from(handle.generation) << 16) | u64::from(handle.slot),
                    )),
                },
            });
            self.entries.sort_by_key(|entry| entry.kind);
        }
        true
    }

    pub fn fireball_tier_and_price(&self) -> Option<(usize, i32)> {
        let slot = self.slot(SpellKind::Fireball)?;
        let tier = usize::from(slot.tier);
        Some((
            tier,
            self.cost_override
                .unwrap_or(FIREBALL_PROPERTIES.tiers[tier].mana_cost),
        ))
    }

    pub fn has_any(&self) -> bool {
        !self.entries.is_empty()
    }

    pub fn observations(&self, mana: i32, alive: bool) -> Vec<SpellObservation> {
        let mut spells: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let spell = entry.slot;
                let (cost, active, additional_requirement) = match entry.kind {
                    SpellKind::Fireball => (
                        self.fireball_tier_and_price()?.1,
                        self.fireball.cooldown > 1,
                        false,
                    ),
                    SpellKind::Heal => {
                        let state = self.heal?;
                        let profile = spell_activation::support_spell_profile(
                            crate::spells::support::HEAL_SPELL_FAMILY,
                            spell.tier,
                        )?;
                        (
                            profile.max_mana,
                            state.active(),
                            profile.mana_regen != 0,
                        )
                    }
                    _ => return None,
                };
                Some(SpellObservation {
                    id: entry.kind.semantic_id(),
                    display_name: entry.kind.display_name().to_owned(),
                    acquired: true,
                    holder_actor: spell.holder,
                    selected: self.selected == entry.kind,
                    tier: spell.tier as i8,
                    unlocked_tier: spell.unlocked,
                    menu_slot: spell.slot,
                    menu_artwork: None,
                    menu_help: None,
                    mana_cost: cost,
                    published_tier_powers: self.powers.tiers(entry.kind),
                    hand: match spell.hands {
                        BOTH => SpellHand::Both,
                        LEFT => SpellHand::Left,
                        RIGHT => SpellHand::Right,
                        _ => SpellHand::None,
                    },
                    marked_hand: spell.mark,
                    availability: if !alive {
                        SpellAvailability::InvalidCaster
                    } else if active {
                        SpellAvailability::Active
                    } else if mana < cost || additional_requirement {
                        SpellAvailability::InsufficientMana
                    } else {
                        SpellAvailability::Ready
                    },
                })
            })
            .collect();
        spells.sort_by_key(|spell| spell.menu_slot);
        spells
    }

    pub fn settle_heal(&mut self, mana: &mut i32) {
        if let Some(state) = &mut self.heal {
            state.settle(mana);
        }
    }

    pub fn visit_heal(&mut self, flags: u8, life: &mut i32, max_life: i32, mana: i32) -> bool {
        let Some(spell) = self.slot(SpellKind::Heal).copied() else {
            return false;
        };
        let Some(state) = self.heal.as_mut() else {
            return false;
        };
        let cast = flags
            & ((if self.selected == SpellKind::Heal {
                0x40
            } else {
                0
            }) | (spell.hands << 4))
            != 0;
        let power = self.powers.get(SpellKind::Heal, spell.tier);
        let sound = state.visit(spell.tier, power, cast, life, max_life, mana);
        if let Some(tier) = state.take_completed_tier() {
            self.slot_mut(SpellKind::Heal).expect("existing Heal").tier = tier;
        }
        sound
    }

    pub fn encode(&self, cmd: &GameCommand, packet: &mut PlayerCommand) -> Result<(), String> {
        let actions = [
            cmd.assign_spell.is_some(),
            cmd.select_spell.is_some(),
            cmd.mark_spell.is_some(),
            cmd.cycle_marked_spell.is_some(),
        ];
        let count = actions.into_iter().filter(|set| *set).count();
        if count == 0 {
            return Ok(());
        }
        if count != 1 || packet.opcode != 0 {
            return Err("spell-menu actions require a separate command".into());
        }
        if let Some(cycle) = &cmd.cycle_marked_spell {
            let (hand, mark) = match cycle.hand {
                SpellAssignmentHand::Left => (LEFT, SpellMarkHand::Left),
                SpellAssignmentHand::Right => (RIGHT, SpellMarkHand::Right),
            };
            let slots = self.entries.iter().map(|entry| entry.slot);
            let current = slots.clone().find(|slot| slot.hands & hand != 0).map(|slot| slot.slot);
            let marked = slots.filter(|slot| slot.mark == mark).map(|slot| (slot.slot, slot.tier));
            if let Some((slot, tier)) = cycle.direction.next_slot(current, marked) {
                packet.opcode = assign_opcode(cycle.hand);
                packet.argument_1 = slot as i8;
                packet.argument_2 = tier as i8;
            }
            return Ok(());
        }
        let (id, holder) = if let Some(assign) = &cmd.assign_spell {
            packet.opcode = assign_opcode(assign.hand);
            packet.argument_2 = assign.tier as i8;
            (&assign.spell_id, assign.holder_actor)
        } else if let Some(mark) = &cmd.mark_spell {
            packet.opcode = MARK;
            packet.argument_2 = match mark.hand {
                SpellMarkHand::None => 0,
                SpellMarkHand::Left => 1,
                SpellMarkHand::Right => 2,
            };
            (&mark.spell_id, mark.holder_actor)
        } else {
            packet.opcode = SELECT;
            (
                cmd.select_spell.as_ref().expect("single selection action"),
                None,
            )
        };
        let spell = self
            .entries
            .iter()
            .find(|entry| id.as_str() == entry.kind.semantic_name())
            .map(|entry| entry.slot)
            .ok_or("spell has not been acquired")?;
        if cmd
            .assign_spell
            .as_ref()
            .is_some_and(|assign| assign.tier > spell.unlocked)
        {
            return Err("spell tier is locked".into());
        }
        if holder.is_some() && holder != spell.holder {
            return Err("spell holder has changed".into());
        }
        packet.argument_1 = spell.slot as i8;
        Ok(())
    }

    pub fn apply_menu(&mut self, packet: PlayerCommand) -> Result<bool, String> {
        if !matches!(packet.opcode, ASSIGN_LEFT | ASSIGN_RIGHT | MARK | SELECT) {
            return Ok(false);
        }
        let index = self
            .entries
            .iter()
            .position(|entry| packet.argument_1 == entry.slot.slot as i8)
            .ok_or("spell slot unavailable")?;
        let kind = self.entries[index].kind;
        if matches!(packet.opcode, ASSIGN_LEFT | ASSIGN_RIGHT) {
            let tier = u8::try_from(packet.argument_2).map_err(|_| "invalid spell tier")?;
            if tier > self.entries[index].slot.unlocked {
                return Err("spell tier is locked".into());
            }
            let hand = if packet.opcode == ASSIGN_LEFT {
                LEFT
            } else {
                RIGHT
            };
            for (other_index, entry) in self.entries.iter_mut().enumerate() {
                if other_index != index {
                    entry.slot.hands &= !hand;
                }
            }
            if kind == SpellKind::Heal && self.heal.is_some_and(|state| state.active()) {
                self.heal.as_mut().expect("active Heal").queue_tier(tier);
            } else {
                self.entries[index].slot.tier = tier;
            }
            self.entries[index].slot.hands |= hand;
        } else if packet.opcode == MARK {
            self.entries[index].slot.mark = match packet.argument_2 {
                0 => SpellMarkHand::None,
                1 => SpellMarkHand::Left,
                2 => SpellMarkHand::Right,
                _ => return Err("invalid spell mark hand".into()),
            };
        } else {
            self.selected = kind;
        }
        Ok(true)
    }

    pub fn visit(&mut self, flags: u8, mana: i32, alive: bool) -> Option<(usize, i32)> {
        let spell = *self.slot(SpellKind::Fireball)?;
        let (tier, cost) = self.fireball_tier_and_price()?;
        let held = flags
            & ((if self.selected == SpellKind::Fireball {
                0x40
            } else {
                0
            }) | (spell.hands << 4))
            != 0;
        self.fireball
            .visit(spell.tier, tier, cost, held, mana, alive)
    }

    pub(super) fn fireball_power(&self, tier: usize) -> u16 {
        self.powers.get(SpellKind::Fireball, tier as u8)
            .unwrap_or(FIREBALL_PROPERTIES.tiers[tier].power)
    }

    pub fn launched(&mut self, tier: usize) {
        self.fireball.launched(tier);
    }

    pub fn update_hash(&self, hash: &mut Sha256) {
        hash.update(self.fireball.cooldown.to_le_bytes());
        if !self.powers.is_empty() {
            hash.update(b"authored-spell-tier-powers/v1");
            for (spell, tier, power) in self.powers.powers() {
                hash.update(spell.semantic_name().as_bytes());
                hash.update([tier]);
                hash.update(power.to_le_bytes());
            }
        }
        if let Some(slot) = self.slot(SpellKind::Fireball).copied() {
            // The initial selection is already part of the world receipt.
            if slot.holder.is_some()
                || slot.tier != slot.unlocked
                || slot.hands != BOTH
                || slot.mark != SpellMarkHand::None
            {
                hash.update(b"authored-spell-slot/v1");
                hash.update([
                    slot.slot,
                    slot.tier,
                    slot.unlocked,
                    slot.hands,
                    slot.mark as u8,
                ]);
                hash.update(slot.holder.map_or(0, |handle| handle.0).to_le_bytes());
            }
        }
        if let Some(heal) = self.slot(SpellKind::Heal).copied() {
            hash.update(b"authored-heal-slot/v1");
            hash.update(
                serde_json::to_vec(&(heal, self.heal, self.selected == SpellKind::Heal))
                    .expect("Heal state serializes"),
            );
        }
    }
}

fn assign_opcode(hand: SpellAssignmentHand) -> i8 {
    match hand {
        SpellAssignmentHand::Left => ASSIGN_LEFT,
        SpellAssignmentHand::Right => ASSIGN_RIGHT,
    }
}

#[cfg(test)]
#[path = "loadout_tests.rs"]
mod tests;
