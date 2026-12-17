//! Synchronous source effect damage against authored actor owners.
use crate::{
    combat::{
        actors::{DamageMailboxMut, DamageWriter},
        area::{Actor, AreaWorld, Shape},
    },
    native_world::creatures::archer::ArrowCollisionTarget,
    renderable_map_chain::RenderableMapChains,
    world::effects::{DamagePulse, DamageWorld},
};

pub(super) struct Targets<'a> {
    pub god_mode: bool,
    pub map: &'a RenderableMapChains,
    pub targets: &'a [ArrowCollisionTarget],
    pub player_damage: &'a mut i32,
    pub player_attacker: &'a mut u16,
    pub goats: &'a mut crate::goat::GoatFamily,
    pub bees: &'a mut super::bees::Bees,
    pub archers: &'a mut super::archers::Archers,
    pub skeletons: &'a mut super::skeletons::Skeletons,
    pub cave_creatures: &'a mut super::cave_creatures::CaveCreatures,
    pub fireflies: &'a mut super::fireflies::Fireflies,
    pub houses: &'a mut super::house::Houses,
    pub dragons: &'a mut super::dragons::Dragons,
}
impl AreaWorld for Targets<'_> {
    fn class3_slots(&self) -> Vec<u16> {
        vec![super::PLAYER]
    }
    fn cell_slots(&self, x: u8, y: u8) -> Vec<u16> {
        self.map.entity_chain(x, y)
    }
    fn actor(&self, slot: u16) -> Option<Actor> {
        let row = self
            .targets
            .iter()
            .find(|row| row.target.source_slot == slot)?;
        Some(Actor {
            source_id: row.target.source_id,
            class: row.target.class,
            model: row.target.model,
            position: row.target.position,
            shape: Shape {
                half_width: row.target.half_width,
                half_depth: row.half_depth,
                vertical_offset: row.target.vertical_offset,
                half_height: row.target.half_height,
            },
            damage_mask: 1,
            control_flags: row.control_flags,
        })
    }
    fn mark_model2(&mut self, _slot: u16) -> Result<(), String> {
        Ok(())
    }
    fn ordinary_damage(&mut self, slot: u16, payload: u16, owner: u16) -> Result<(), String> {
        self.submit(slot, payload, owner, DamageWriter::Ordinary);
        Ok(())
    }
}
impl Targets<'_> {
    pub(super) fn submit(&mut self, slot: u16, payload: u16, owner: u16, writer: DamageWriter) {
        let payload = if self.god_mode && owner == super::PLAYER && slot != owner && payload != 0 {
            crate::debug_cheats::LETHAL_DAMAGE
        } else { i32::from(payload) };
        if slot == super::PLAYER {
            DamageMailboxMut::new(self.player_damage, self.player_attacker).submit(
                i32::from(payload),
                owner,
                writer,
            );
        } else if self.dragons.roots.contains_key(&slot) || self.dragons.parts.contains_key(&slot) {
            self.dragons.submit_damage(slot, payload, owner);
        } else if self.houses.rows.contains_key(&slot) {
            self.houses.submit_damage(slot, payload, owner);
        } else if self.fireflies.rows.contains_key(&slot) {
            self.fireflies
                .submit_damage(slot, i32::from(payload), owner);
        } else if self.archers.0.contains_key(&slot) {
            self.archers.submit_damage(slot, owner, i32::from(payload));
        } else if self.skeletons.0.contains_key(&slot) {
            self.skeletons
                .submit_damage(slot, owner, i32::from(payload));
        } else if self.cave_creatures.rows.contains_key(&slot) {
            self.cave_creatures.submit_damage(slot, i32::from(payload), owner, writer);
        } else if self.bees.0.contains_key(&slot) {
            self.bees.submit_damage(slot, payload, owner);
        } else {
            self.goats.submit_source_damage(slot, payload, owner);
        }
    }
}
impl DamageWorld for Targets<'_> {
    fn model45_slots(&self) -> Vec<u16> {
        Vec::new()
    }
    fn model45_contact(&self, _request: DamagePulse, _slot: u16) -> Result<bool, String> {
        Ok(false)
    }
}
