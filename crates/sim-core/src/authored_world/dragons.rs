//! Standalone Dragon roots and sixteen source-ordered body carriers.
use crate::{
    FlightWorld, Position,
    combat::actors::{DamageMailboxMut, DamageWriter},
    goat::GoatPlayerTarget,
    native_world::{
        AuthoredDragonPart, AuthoredDragonRuntime, ImportedCreatureRuntime,
        ImportedCreature, FireballCollisionTarget,
        creatures::archer::ArrowCollisionTarget,
        creatures::dragon::{self, portable},
    },
    renderable_map_chain::RenderableMapChains,
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct DragonRoot {
    pub source: ImportedCreature,
    pub runtime: ImportedCreatureRuntime,
    pub state: AuthoredDragonRuntime,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Dragons {
    pub roots: BTreeMap<u16, DragonRoot>,
    pub parts: BTreeMap<u16, AuthoredDragonPart>,
    constructor_phase: u8,
    initialized: bool,
}

#[derive(Default)]
pub(super) struct DragonVisit {
    pub fireball: Option<dragon::DragonFireballLaunch>,
    pub attack_tail_due: bool,
    pub death: Option<portable::DragonDeath>,
    pub death_burst: bool,
    pub kill_credit: Option<u16>,
}

const BINDINGS: portable::DragonConstructionBindings = portable::DragonConstructionBindings {
    descriptor: 0,
    root_particle: 0,
    first_part_particle: 0,
};

impl Dragons {
    /// Caller supplies a real generic-arena root slot after the source's
    /// sixteen-free-slot admission. Parts are allocated in constructor order.
    pub fn insert_root(
        &mut self,
        slot: u16,
        position: Position,
        max_life: i32,
        global_rng: u32,
    ) -> Result<(), String> {
        if slot == 0
            || max_life <= 0
            || self.roots.contains_key(&slot)
            || self.parts.contains_key(&slot)
        {
            return Err("invalid or repeated Dragon root slot".into());
        }
        let phase = self.constructor_phase;
        self.constructor_phase = phase.wrapping_add(1);
        let (source, runtime, state) =
            portable::root(slot, 0, position, max_life, global_rng, phase, BINDINGS);
        self.roots.insert(
            slot,
            DragonRoot {
                source,
                runtime,
                state,
            },
        );
        self.initialized = true;
        Ok(())
    }

    /// Caller allocates each real body slot. The first may keep the root's
    /// initial 2250 mana; subsequent bodies and root carry the source's 140.
    pub fn insert_part(&mut self, root_slot: u16, slot: u16) -> Result<(), String> {
        if slot == 0 || self.roots.contains_key(&slot) || self.parts.contains_key(&slot) {
            return Err("invalid or repeated Dragon body slot".into());
        }
        let root = self
            .roots
            .get_mut(&root_slot)
            .ok_or("Dragon body has no current root")?;
        let mut previous = root_slot;
        let mut next = root.runtime.linked_head;
        let mut count = 0usize;
        while next != 0 {
            if count >= dragon::DRAGON_PART_COUNT {
                return Err("Dragon body chain is cyclic".into());
            }
            let part = self
                .parts
                .get(&next)
                .ok_or("Dragon body chain lost an allocated part")?;
            previous = next;
            next = part.next_entity_index;
            count += 1;
        }
        if count == dragon::DRAGON_PART_COUNT {
            return Err("Dragon body is already complete".into());
        }
        let part = portable::part(&mut root.source, slot, count, previous, BINDINGS);
        if previous == root_slot {
            root.runtime.linked_head = slot;
        } else {
            self.parts
                .get_mut(&previous)
                .expect("linked Dragon body")
                .next_entity_index = slot;
        }
        self.parts.insert(slot, part);
        Ok(())
    }

    pub fn begin_turn(&mut self, player: Position) {
        for root in self
            .roots
            .values_mut()
            .filter(|row| row.source.active && row.source.drawing_enabled)
        {
            if let Some(value) = crate::native_world::creatures::authored::step_root_proximity(
                &mut root.source,
                root.state.control_flags,
                player,
            ) {
                let mut part = root.runtime.linked_head;
                for _ in 0..dragon::DRAGON_PART_COUNT {
                    if part == 0 {
                        break;
                    }
                    let Some(row) = self.parts.get_mut(&part).filter(|row| row.active) else {
                        break;
                    };
                    row.source_byte_39 = value;
                    part = row.next_entity_index;
                }
            }
        }
    }

    pub fn submit_damage(&mut self, slot: u16, damage: impl Into<i32>, attacker: u16) -> bool {
        let damage = damage.into();
        if damage == 0 || attacker == 0 || slot == attacker {
            return false;
        }
        if let Some(root) = self.roots.get_mut(&slot).filter(|row| row.alive()) {
            return DamageMailboxMut::new(
                &mut root.runtime.pending_damage,
                &mut root.source.pending_word_0x62,
            )
            .submit(damage.into(), attacker, DamageWriter::Ordinary);
        }
        if let Some(part) = self
            .parts
            .get_mut(&slot)
            .filter(|row| row.active && row.drawing_enabled && row.life >= 0)
        {
            return DamageMailboxMut::new(&mut part.pending_damage, &mut part.pending_word_0x62)
                .submit(damage.into(), attacker, DamageWriter::Ordinary);
        }
        false
    }

    pub fn predecessor(&self, slot: u16) -> Option<dragon::DragonPredecessor> {
        if let Some(root) = self.roots.get(&slot) {
            return Some(dragon::DragonPredecessor {
                class: 5,
                position: root.source.position,
                yaw: Some(root.source.yaw),
            });
        }
        self.parts.get(&slot).map(|part| dragon::DragonPredecessor {
            class: 5,
            position: part.position,
            yaw: Some(part.yaw),
        })
    }

    pub fn visit_part<W: FlightWorld>(
        &mut self,
        slot: u16,
        predecessor: dragon::DragonPredecessor,
        world: &W,
    ) -> Result<DragonVisit, String> {
        let part = self
            .parts
            .get_mut(&slot)
            .ok_or("Dragon body source disappeared")?;
        let mut result = DragonVisit::default();
        if part.action == dragon::DRAGON_KILL_ACTION && part.source_byte_3e & 7 == 0 {
            result.death = Some(portable::prepare_death(
                part.position,
                part.yaw,
                part.mana,
                &mut part.entity_rng,
            ));
            result.death_burst = part.control_flags & 0x10_0000 == 0;
            part.drawing_enabled = false;
            part.control_flags |= 0x400;
        } else if !portable::visit_part(part, predecessor, world) {
            return Err("Dragon body predecessor or action is invalid".into());
        }
        part.source_byte_3e = part.source_byte_3e.wrapping_add(1);
        Ok(result)
    }

    pub fn visit_root<W: FlightWorld>(
        &mut self,
        slot: u16,
        world: &W,
        players: &[GoatPlayerTarget],
        target: Option<GoatPlayerTarget>,
        frozen: &[u16],
        map: &RenderableMapChains,
        threats: &[dragon::DragonProjectileThreat],
    ) -> Result<DragonVisit, String> {
        let roots = self
            .roots
            .values()
            .map(|row| row.source)
            .collect::<Vec<_>>();
        let states = self.roots.values().map(|row| row.state).collect::<Vec<_>>();
        let mut parts = self.parts.values().copied().collect::<Vec<_>>();
        let row = self
            .roots
            .get_mut(&slot)
            .ok_or("Dragon root source disappeared")?;
        let lifecycle = portable::lifecycle(&mut row.source, &row.runtime, &mut parts);
        let mut result = DragonVisit::default();
        let mut retaliation = None;
        if lifecycle.handled {
            result.kill_credit = lifecycle.pre_kill_credit;
            if lifecycle.death_due {
                result.death = Some(portable::prepare_death(
                    row.source.position,
                    row.source.yaw,
                    row.source.mana,
                    &mut row.source.entity_rng,
                ));
                result.death_burst = row.state.control_flags & 0x10_0000 == 0;
                row.source.drawing_enabled = false;
                row.state.control_flags |= 0x400;
            }
        } else {
            match row.source.action {
                dragon::DRAGON_ROAM_ACTION => {
                    portable::roam(
                        &mut row.source,
                        &mut row.runtime,
                        &mut row.state,
                        &parts,
                        players,
                        frozen,
                        &roots,
                        &states,
                        world,
                        map,
                        threats,
                    );
                }
                dragon::DRAGON_ATTACK_ACTION => {
                    let (_, fireball, tail_due) = portable::attack(
                        &mut row.source,
                        &mut row.runtime,
                        &mut row.state,
                        &parts,
                        target,
                        frozen,
                        &roots,
                        &states,
                        world,
                        false,
                    );
                    result.fireball = fireball;
                    result.attack_tail_due = tail_due;
                }
                dragon::DRAGON_LINK_ACTION => {
                    let (_, peer) = portable::linked(
                        &mut row.source,
                        &mut row.runtime,
                        &mut row.state,
                        &parts,
                        frozen,
                        &roots,
                        &states,
                        world,
                        map,
                        threats,
                    );
                    retaliation = peer;
                }
                action => return Err(format!("unsupported standalone Dragon action {action}")),
            }
        }
        if !result.attack_tail_due {
            row.source.source_byte_3e = row.source.source_byte_3e.wrapping_add(1);
            row.source.phase = row.source.phase.wrapping_add(1);
        }
        for part in parts {
            self.parts.insert(part.source_entity_index, part);
        }
        if let Some((peer, attacker)) = retaliation {
            if let Some(row) = self.roots.get_mut(&peer) {
                row.source.word_0x96_150 = attacker;
                row.source.action = dragon::DRAGON_ATTACK_ACTION;
                row.state.linked_entity_index = 0;
            }
        }
        Ok(result)
    }

    /// Run after projectile allocation/target feedback on action2 visits.
    pub fn finish_attack<W: FlightWorld>(
        &mut self,
        slot: u16,
        world: &W,
        map: &RenderableMapChains,
        threats: &[dragon::DragonProjectileThreat],
    ) -> Result<(), String> {
        let row = self
            .roots
            .get_mut(&slot)
            .ok_or("Dragon attack lost its source")?;
        portable::attack_tail(&mut row.source, &mut row.state, world, map, threats);
        row.source.source_byte_3e = row.source.source_byte_3e.wrapping_add(1);
        row.source.phase = row.source.phase.wrapping_add(1);
        Ok(())
    }

    /// Old games with no Dragons retain their historic replay receipt.
    pub fn hash(&self, digest: &mut sha2::Sha256, global_rng: u32) {
        use sha2::Digest;
        if !self.initialized {
            return;
        }
        digest.update(b"authored-dragons/v1\0");
        digest.update(global_rng.to_le_bytes());
        digest.update([self.constructor_phase]);
        digest.update((self.roots.len() as u32).to_le_bytes());
        for (&slot, row) in &self.roots {
            let s = &row.source;
            let r = &row.runtime;
            let d = &row.state;
            for v in [
                slot,
                s.source_entity_index,
                s.entity_rng,
                s.authored_index,
                s.subspell_index,
                s.pending_word_0x62,
                s.word_0x26,
                s.word_0x24,
                s.word_0x96_150,
                s.particle_index,
                s.position.x,
                s.position.y,
                r.source_entity_index,
                r.descriptor_index,
                r.linked_head,
                d.source_entity_index,
                d.entity_id,
                d.stage_relation,
                d.parent_entity_index,
                d.alliance_duration,
                d.linked_entity_index,
            ] {
                digest.update(v.to_le_bytes());
            }
            for v in [
                s.minimum_speed,
                s.maximum_speed,
                s.actual_speed,
                s.yaw,
                s.pitch,
                s.roll,
                s.fov,
                s.shift_rot_x,
                s.shift_rot_y,
                s.position.z,
                d.stage_remaining,
                d.word_0x36,
                d.dodge_remaining,
                d.render_yaw,
                d.render_pitch,
                d.render_roll,
                d.render_fov,
            ] {
                digest.update(v.to_le_bytes());
            }
            for v in [
                s.max_life,
                s.life,
                s.mana,
                s.max_mana,
                s.dword_0x10,
                r.pending_damage,
            ] {
                digest.update(v.to_le_bytes());
            }
            digest.update(d.parent_generation.to_le_bytes());
            digest.update(d.control_flags.to_le_bytes());
            digest.update([
                s.model,
                s.action,
                s.byte_0x3b,
                s.byte_0x46_70,
                s.source_byte_3e,
                s.source_byte_39,
                s.phase,
                u8::from(s.drawing_enabled),
                u8::from(s.active),
                r.byte_0x38,
                r.xtype,
                d.stage_var1,
                d.stage_var2,
                d.font_type_index,
                u8::from(d.movement_blocked),
            ]);
        }
        digest.update((self.parts.len() as u32).to_le_bytes());
        for (&slot, p) in &self.parts {
            for v in [
                slot,
                p.source_entity_index,
                p.root_authored_index,
                p.entity_id,
                p.entity_rng,
                p.parent_entity_index,
                p.previous_entity_index,
                p.next_entity_index,
                p.pending_word_0x62,
                p.word_0x24,
                p.word_0x26,
                p.subspell_index,
                p.particle_index,
                p.position.x,
                p.position.y,
            ] {
                digest.update(v.to_le_bytes());
            }
            for v in [
                p.word_0x36,
                p.yaw,
                p.pitch,
                p.roll,
                p.fov,
                p.render_yaw,
                p.render_pitch,
                p.render_roll,
                p.render_fov,
                p.position.z,
            ] {
                digest.update(v.to_le_bytes());
            }
            for v in [p.pending_damage, p.max_life, p.life, p.mana] {
                digest.update(v.to_le_bytes());
            }
            digest.update(p.control_flags.to_le_bytes());
            digest.update([
                p.model,
                p.action,
                p.source_byte_3e,
                p.source_byte_39,
                u8::from(p.drawing_enabled),
                u8::from(p.active),
            ]);
        }
    }
}

impl DragonRoot {
    pub fn alive(&self) -> bool {
        self.source.active && self.source.drawing_enabled && self.source.life >= 0
    }
    pub fn collision_target(&self) -> ArrowCollisionTarget {
        let s = &self.source;
        let d = &self.state;
        ArrowCollisionTarget {
            target: FireballCollisionTarget {
                source_slot: s.source_entity_index,
                source_id: d.entity_id,
                class: 5,
                model: 0,
                position: s.position,
                half_width: d.render_pitch,
                vertical_offset: d.render_yaw,
                half_height: d.render_fov,
            },
            half_depth: d.render_roll,
            control_flags: d.control_flags,
            mana: s.mana,
        }
    }
}

pub(super) fn part_collision_target(part: &AuthoredDragonPart) -> ArrowCollisionTarget {
    ArrowCollisionTarget {
        target: FireballCollisionTarget {
            source_slot: part.source_entity_index,
            source_id: part.entity_id,
            class: 5,
            model: 0,
            position: part.position,
            half_width: part.render_pitch,
            vertical_offset: part.render_yaw,
            half_height: part.render_fov,
        },
        half_depth: part.render_roll,
        control_flags: part.control_flags,
        mana: part.mana,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tile;

    struct Flat;
    impl FlightWorld for Flat {
        fn ground_height(&self, _: Position) -> i16 {
            0
        }
        fn ceiling_height(&self, _: Position) -> Option<i16> {
            None
        }
        fn material_mask(&self, _: Position) -> u32 {
            0
        }
        fn angle_flags(&self, _: Tile) -> u8 {
            0
        }
    }

    #[test]
    fn source_chain_body_hit_propagates_then_each_part_dies_on_its_own_phase() {
        let mut dragons = Dragons::default();
        let position = Position {
            x: 32768,
            y: 32768,
            z: 512,
        };
        dragons.insert_root(2, position, 4000, 77).unwrap();
        for slot in 3..=18 {
            dragons.insert_part(2, slot).unwrap();
        }
        assert_eq!(dragons.roots[&2].runtime.linked_head, 3);
        assert_eq!(dragons.parts[&3].mana, 2250);
        assert_eq!(dragons.parts[&4].mana, 140);
        assert_eq!(dragons.roots[&2].source.mana, 140);
        for slot in 3..=18 {
            assert_eq!(dragons.parts[&slot].previous_entity_index, slot - 1);
            assert_eq!(
                dragons.parts[&slot].next_entity_index,
                if slot == 18 { 0 } else { slot + 1 }
            );
        }
        dragons.begin_turn(position);
        assert!(dragons.submit_damage(18, 4250, 1));
        let previous = dragons.predecessor(17).unwrap();
        dragons.visit_part(18, previous, &Flat).unwrap();
        assert_eq!(
            (dragons.parts[&18].life, dragons.parts[&18].word_0x26),
            (-250, 1)
        );
        let map = RenderableMapChains::with_max_slot(32);
        let hit = dragons
            .visit_root(2, &Flat, &[], None, &[2], &map, &[])
            .unwrap();
        assert!(hit.death.is_none());
        assert_eq!(
            (
                dragons.roots[&2].source.life,
                dragons.roots[&2].source.action
            ),
            (-250, dragon::DRAGON_PRE_KILL_ACTION)
        );
        let prekill = dragons
            .visit_root(2, &Flat, &[], None, &[2], &map, &[])
            .unwrap();
        assert_eq!(prekill.kill_credit, Some(1));
        assert!(
            dragons
                .parts
                .values()
                .all(|part| part.action == dragon::DRAGON_KILL_ACTION)
        );
        dragons.parts.get_mut(&3).unwrap().source_byte_3e = 0;
        let death = dragons
            .visit_part(3, dragons.predecessor(2).unwrap(), &Flat)
            .unwrap();
        assert_eq!(death.death.unwrap().mana, 2250);
        assert!(death.death_burst && !dragons.parts[&3].drawing_enabled);
    }

    #[test]
    fn source_roam_acquires_player_and_emits_guided_attack_before_tail() {
        let mut dragons = Dragons::default();
        let position = Position {
            x: 32768,
            y: 32768,
            z: 512,
        };
        dragons.insert_root(2, position, 4000, 77).unwrap();
        for slot in 3..=18 {
            dragons.insert_part(2, slot).unwrap();
        }
        let mut player_position = position;
        crate::move_entity(&mut player_position, dragons.roots[&2].source.yaw, 0, 1200);
        let player = GoatPlayerTarget {
            entity_index: 1,
            position: player_position,
            control_flags: 0,
        };
        let map = RenderableMapChains::with_max_slot(32);
        let mut launch = None;
        for _ in 0..70 {
            dragons.begin_turn(player_position);
            let visit = dragons
                .visit_root(2, &Flat, &[player], Some(player), &[2], &map, &[])
                .unwrap();
            if visit.fireball.is_some() {
                launch = visit.fireball;
            }
            if visit.attack_tail_due {
                dragons.finish_attack(2, &Flat, &map, &[]).unwrap();
            }
            if launch.is_some() {
                break;
            }
        }
        let launch = launch.expect("ordinary source cadence acquires and fires at the player");
        assert_eq!(
            (
                launch.owner_entity_index,
                launch.target_entity_index,
                launch.payload
            ),
            (2, 1, 500)
        );
    }
}
