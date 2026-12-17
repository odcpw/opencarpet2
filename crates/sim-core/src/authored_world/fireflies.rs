//! Standalone package Fireflies bound to the source family's shared callbacks.
use crate::native_world::creatures::firefly::portable;
use crate::native_world::{
    AuthoredFireflyRuntime, ImportedCreatureRuntime, ImportedCreature,
};
use crate::{
    Position,
    combat::actors::{DamageMailboxMut, DamageWriter},
};
use std::collections::BTreeMap;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct FireflyRecord {
    pub source: ImportedCreature,
    pub runtime: ImportedCreatureRuntime,
    pub state: AuthoredFireflyRuntime,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Fireflies {
    pub rows: BTreeMap<u16, FireflyRecord>,
    constructor_phase: u8,
    initialized: bool,
}

impl Fireflies {
    pub fn begin_turn(&mut self, player: Position) {
        for row in self
            .rows
            .values_mut()
            .filter(|row| row.source.active && row.source.drawing_enabled)
        {
            crate::native_world::creatures::authored::step_root_proximity(
                &mut row.source,
                row.state.control_flags,
                player,
            );
        }
    }

    pub fn insert(
        &mut self,
        slot: u16,
        position: Position,
        max_life: i32,
        global_rng: u32,
    ) -> Result<(), String> {
        if slot == 0 || max_life <= 0 || self.rows.contains_key(&slot) {
            return Err("invalid or repeated Firefly slot".into());
        }
        let phase = self.constructor_phase;
        self.constructor_phase = self.constructor_phase.wrapping_add(1);
        self.initialized = true;
        let (source, runtime, state) = portable::construct(
            slot,
            None,
            position,
            None,
            max_life,
            slot.wrapping_add(global_rng as u16),
            phase,
        );
        self.rows.insert(
            slot,
            FireflyRecord {
                source,
                runtime,
                state,
            },
        );
        Ok(())
    }

    pub fn submit_damage(&mut self, slot: u16, damage: i32, attacker: u16) {
        if let Some(row) = self.rows.get_mut(&slot) {
            if damage <= 0
                || attacker == 0
                || slot == attacker
                || !row.source.active
                || !row.source.drawing_enabled
                || row.source.life < 0
            {
                return;
            }
            DamageMailboxMut::new(
                &mut row.runtime.pending_damage,
                &mut row.source.pending_word_0x62,
            )
            .submit(damage, attacker, DamageWriter::Ordinary);
        }
    }

    pub fn submit_contact(&mut self, slot: u16, damage: u16, attacker: u16) {
        if let Some(row) = self.rows.get_mut(&slot) {
            if !row.alive() || slot == attacker {
                return;
            }
            DamageMailboxMut::new(
                &mut row.runtime.pending_damage,
                &mut row.source.pending_word_0x62,
            )
            .submit(i32::from(damage), attacker, DamageWriter::Contact);
        }
    }
}

#[derive(Default)]
pub(super) struct FireflyVisit {
    pub sound: Option<u16>,
    pub contact: Option<crate::native_world::creatures::firefly::FireflyContact>,
    pub fireball: Option<crate::native_world::creatures::firefly::FireflyFireballLaunch>,
    pub death: Option<(Position, i16, i32)>,
    pub death_burst: bool,
    pub kill_credit: Option<u16>,
}

impl FireflyRecord {
    pub fn alive(&self) -> bool {
        self.source.active && self.source.drawing_enabled && self.source.life >= 0
    }

    pub fn collision_target(
        &self,
        slot: u16,
    ) -> crate::native_world::creatures::archer::ArrowCollisionTarget {
        use crate::native_world::{
            FireballCollisionTarget, creatures::archer::ArrowCollisionTarget,
        };
        ArrowCollisionTarget {
            target: FireballCollisionTarget {
                source_slot: slot,
                source_id: slot,
                class: 5,
                model: self.source.model,
                position: self.source.position,
                half_width: self.source.shift_rot_x,
                vertical_offset: 0,
                half_height: self.source.shift_rot_y,
            },
            half_depth: self.source.shift_rot_x,
            control_flags: self.state.control_flags,
            mana: self.source.mana,
        }
    }

    fn peer(&self) -> crate::native_world::creatures::firefly::linked::FireflyPeer {
        use crate::native_world::creatures::firefly::{FIREFLY_MODEL, linked::FireflyPeer};
        FireflyPeer {
            source_id: self.state.entity_id,
            position: self.source.position,
            yaw: self.source.yaw,
            life: self.source.life,
            drawing_enabled: self.source.drawing_enabled,
            class: 5,
            model: FIREFLY_MODEL,
            action: self.source.action,
            target: self.source.word_0x96_150,
            linked: self.state.linked_entity_index,
            actual_speed: self.source.actual_speed,
            maximum_speed: self.source.maximum_speed,
        }
    }
}

impl Fireflies {
    /// One source-ordered visit. `frozen` is the model-19 prepass list, while
    /// its addresses are resolved against the current family rows on each visit.
    pub fn visit<W: crate::FlightWorld>(
        &mut self,
        slot: u16,
        world: &W,
        player: Position,
        player_yaw: i16,
        player_life: i32,
        player_frozen: bool,
        frozen: &[u16],
    ) -> Result<FireflyVisit, String> {
        use crate::native_world::creatures::firefly::{
            FIREFLY_ATTACK_ACTION, FIREFLY_LINKED_ACTION, FIREFLY_ROAM_ACTION, FireflyAttackTarget,
            FireflyDamageObservation, linked,
        };
        let before = self.rows.get(&slot).ok_or("Firefly source disappeared")?;
        let linked_parent = before.state.linked_entity_index;
        let attacker = before.source.pending_word_0x62;
        let linked_hit = before.source.action == FIREFLY_LINKED_ACTION
            && linked_parent != 0
            && (attacker != 0 || before.source.life < 0)
            && self
                .rows
                .get(&linked_parent)
                .is_some_and(|parent| linked::valid_parent(Some(parent.peer())));
        if linked_hit && linked_parent != slot {
            let parent = self
                .rows
                .get_mut(&linked_parent)
                .expect("validated Firefly parent");
            parent.source.word_0x96_150 = attacker;
            parent.source.action = FIREFLY_ATTACK_ACTION;
            parent.state.linked_entity_index = 0;
        }
        let attacker_is_firefly = self
            .rows
            .get(&attacker)
            .is_some_and(|row| row.source.active);
        let peers: BTreeMap<_, _> = self
            .rows
            .iter()
            .map(|(&id, row)| (id, row.peer()))
            .collect();
        let row = self.rows.get_mut(&slot).expect("live Firefly slot");
        let mut events = Vec::new();
        let lifecycle = portable::lifecycle(
            &mut row.source,
            &row.runtime,
            &mut row.state,
            world,
            Some(FireflyDamageObservation::without_child(attacker_is_firefly)),
            |_| attacker_is_firefly,
            &mut events,
        )?;
        if linked_hit && linked_parent == slot {
            row.source.word_0x96_150 = attacker;
        }
        let mut visit = FireflyVisit::default();
        if lifecycle.handled {
            visit.kill_credit = lifecycle.pre_kill_credit;
            if lifecycle.death_due {
                visit.death_burst = row.state.control_flags & 0x10_0000 == 0;
                if row.source.mana > 0 {
                    row.source.entity_rng =
                        crate::campaign::source_rng::next_rng16(row.source.entity_rng);
                    visit.death = Some((row.source.position, row.source.yaw, row.source.mana));
                } else {
                    visit.death = Some((row.source.position, row.source.yaw, 0));
                }
                row.source.drawing_enabled = false;
                row.state.control_flags |= 0x400;
            }
        } else {
            match row.source.action {
                FIREFLY_ROAM_ACTION => {
                    portable::motion(&mut row.source, &mut row.state, world);
                    portable::roam_scan(
                        &mut row.source,
                        &mut row.state,
                        |source| {
                            Ok((player_frozen
                                && portable::class3_distance(source, player, 0, true).is_some())
                            .then_some(super::PLAYER))
                        },
                        |source| {
                            Ok(frozen
                                .iter()
                                .copied()
                                .filter(|peer| *peer != slot)
                                .filter_map(|peer| {
                                    peers.get(&peer).filter(|p| p.linked == 0).and_then(|p| {
                                        portable::peer_distance(source, p.position, false)
                                            .map(|d| (peer, d))
                                    })
                                })
                                .min_by_key(|&(_, distance)| distance)
                                .map(|(peer, _)| peer))
                        },
                    )?;
                }
                FIREFLY_ATTACK_ACTION => {
                    portable::motion(&mut row.source, &mut row.state, world);
                    let address = row.source.word_0x96_150;
                    let target = if address == super::PLAYER && player_life >= 0 {
                        Some(FireflyAttackTarget {
                            entity_index: address,
                            class: 3,
                            model: 0,
                            position: player,
                            yaw: player_yaw,
                            live: true,
                        })
                    } else {
                        peers
                            .get(&address)
                            .filter(|p| p.life >= 0 && p.drawing_enabled)
                            .map(|p| FireflyAttackTarget {
                                entity_index: address,
                                class: p.class,
                                model: p.model,
                                position: p.position,
                                yaw: p.yaw,
                                live: true,
                            })
                    };
                    let attack = portable::charge(&mut row.source, &row.state, target, |source| {
                        for id in frozen {
                            if let Some(peer) = peers.get(id)
                                && let Some(heading) = portable::separation_heading(
                                    source,
                                    row.state.entity_id,
                                    peer.source_id,
                                    peer.position,
                                    false,
                                )
                            {
                                source.roll = heading;
                                break;
                            }
                        }
                        Ok(())
                    })?;
                    visit.sound = attack.sound_id;
                    visit.contact = attack.contact;
                    visit.fireball = attack.fireball;
                }
                FIREFLY_LINKED_ACTION => {
                    if row.state.linked_entity_index == 0 {
                        row.source.action = FIREFLY_ROAM_ACTION;
                    } else {
                        let valid = linked::valid_parent(
                            peers.get(&row.state.linked_entity_index).copied(),
                        );
                        portable::motion(&mut row.source, &mut row.state, world);
                        linked::after_motion(
                            &mut row.source,
                            &mut row.state,
                            valid,
                            frozen,
                            Position::default(),
                            |id| Ok(peers.get(&id).copied()),
                        )?;
                    }
                }
                action => return Err(format!("unsupported authored Firefly action {action}")),
            }
        }
        row.source.source_byte_3e = row.source.source_byte_3e.wrapping_add(1);
        row.source.phase = row.source.phase.wrapping_add(1);
        Ok(visit)
    }
}

impl Fireflies {
    /// Include only initialized families so old packages retain their receipts.
    pub fn hash(&self, digest: &mut sha2::Sha256, global_rng: u32) {
        use sha2::Digest;
        if !self.initialized {
            return;
        }
        digest.update(b"authored-firefly/v1");
        digest.update(global_rng.to_le_bytes());
        digest.update([self.constructor_phase]);
        digest.update((self.rows.len() as u64).to_le_bytes());
        for (&slot, row) in &self.rows {
            let s = &row.source;
            let r = &row.runtime;
            let f = &row.state;
            macro_rules! fields { ($($value:expr),* $(,)?) => { $(digest.update($value.to_le_bytes());)* }; }
            fields!(
                slot,
                s.source_entity_index,
                s.entity_rng,
                s.authored_index,
                s.minimum_speed,
                s.maximum_speed,
                s.actual_speed,
                s.max_life,
                s.life,
                s.mana,
                s.max_mana,
                s.subspell_index,
                s.dword_0x10,
                s.pending_word_0x62,
                s.word_0x26,
                s.word_0x24,
                s.word_0x96_150,
                s.particle_index,
                s.yaw,
                s.pitch,
                s.roll,
                s.fov,
                s.shift_rot_x,
                s.shift_rot_y,
                s.position.x,
                s.position.y,
                s.position.z,
                r.source_entity_index,
                r.descriptor_index,
                r.pending_damage,
                r.linked_head,
                f.source_entity_index,
                f.entity_id,
                f.parent_entity_index,
                f.parent_generation,
                f.word_0x2e,
                f.alliance_duration,
                f.stage_relation,
                f.linked_entity_index,
                f.control_flags,
                f.descriptor_index,
                f.stage_target.x,
                f.stage_target.y,
                f.stage_target.z
            );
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
                f.byte_0x38,
                f.xtype,
                f.stage_var1,
                f.stage_var2,
                u8::from(f.movement_blocked),
            ]);
            match f.authored_index {
                Some(index) => {
                    digest.update([1]);
                    digest.update(index.to_le_bytes());
                }
                None => digest.update([0]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FlightWorld, Tile};
    use sha2::{Digest, Sha256};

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
    fn standalone_firefly_hit_runs_source_death_and_deferred_hide() {
        let mut family = Fireflies::default();
        let position = Position {
            x: 32768,
            y: 32768,
            z: 512,
        };
        family.insert(3, position, 60, 17).unwrap();
        family.submit_damage(3, 61, 1);
        let hit = family
            .visit(3, &Flat, position, 0, 100, true, &[3])
            .unwrap();
        assert!(hit.death.is_none());
        assert_eq!(family.rows[&3].source.life, -1);
        assert_eq!(
            family.rows[&3].source.action,
            crate::native_world::creatures::firefly::FIREFLY_PRE_KILL_ACTION
        );
        let credit = family
            .visit(3, &Flat, position, 0, 100, true, &[3])
            .unwrap();
        assert_eq!(credit.kill_credit, Some(1));
        assert!(family.rows[&3].source.drawing_enabled);
        let mut death = None;
        for _ in 0..16 {
            let visit = family.visit(3, &Flat, position, 0, 100, true, &[]).unwrap();
            if visit.death.is_some() {
                death = Some(visit);
                break;
            }
        }
        let death = death.expect("action-157 source cadence produced death");
        assert!(death.death_burst);
        assert!(death.death.unwrap().2 > 0);
        assert!(!family.rows[&3].source.drawing_enabled);
        assert!(
            family.rows.contains_key(&3),
            "hide remains allocated until the next prepass"
        );
    }

    #[test]
    fn uninitialized_family_does_not_change_historical_receipt() {
        let family = Fireflies::default();
        let before = Sha256::digest(b"prior-state");
        let mut digest = Sha256::new();
        digest.update(b"prior-state");
        family.hash(&mut digest, 99);
        assert_eq!(digest.finalize(), before);
    }

    #[test]
    fn contact_and_ordinary_damage_keep_source_mailbox_order() {
        let mut family = Fireflies::default();
        family.insert(3, Position::default(), 60, 0).unwrap();
        family.submit_damage(3, 5, 1);
        family.submit_damage(3, 7, 1);
        assert_eq!(family.rows[&3].runtime.pending_damage, 12);
        family.submit_contact(3, 4, 2);
        assert_eq!(family.rows[&3].runtime.pending_damage, 4);
        assert_eq!(family.rows[&3].source.pending_word_0x62, 2);
        family.rows.get_mut(&3).unwrap().source.pending_word_0x62 = 0;
        family.submit_contact(3, 3, 2);
        assert_eq!(family.rows[&3].runtime.pending_damage, 7);
    }

    #[test]
    fn linked_firefly_follows_current_peer_attack_and_target() {
        use crate::native_world::creatures::firefly::{
            FIREFLY_ATTACK_ACTION, FIREFLY_LINKED_ACTION,
        };
        let mut family = Fireflies::default();
        let position = Position {
            x: 32768,
            y: 32768,
            z: 512,
        };
        family.insert(3, position, 60, 17).unwrap();
        family
            .insert(
                4,
                Position {
                    x: 33000,
                    ..position
                },
                60,
                17,
            )
            .unwrap();
        {
            let follower = family.rows.get_mut(&3).unwrap();
            follower.source.action = FIREFLY_LINKED_ACTION;
            follower.source.source_byte_3e = 0;
            follower.source.byte_0x46_70 = 5;
            follower.state.linked_entity_index = 4;
        }
        {
            let parent = family.rows.get_mut(&4).unwrap();
            parent.source.action = FIREFLY_ATTACK_ACTION;
            parent.source.word_0x96_150 = 1;
        }
        family
            .visit(3, &Flat, position, 0, 100, true, &[3, 4])
            .unwrap();
        let follower = &family.rows[&3];
        assert_eq!(follower.source.action, FIREFLY_ATTACK_ACTION);
        assert_eq!(follower.source.word_0x96_150, 1);
        assert_eq!(follower.source.byte_0x46_70, 0);
        assert_eq!(follower.state.linked_entity_index, 0);
    }

    #[test]
    fn linked_firefly_damage_alerts_parent_before_own_hit() {
        use crate::native_world::creatures::firefly::{
            FIREFLY_ATTACK_ACTION, FIREFLY_LINKED_ACTION,
        };
        let mut family = Fireflies::default();
        let position = Position {
            x: 32768,
            y: 32768,
            z: 512,
        };
        family.insert(3, position, 60, 17).unwrap();
        family
            .insert(
                4,
                Position {
                    x: 33000,
                    ..position
                },
                60,
                17,
            )
            .unwrap();
        family.rows.get_mut(&3).unwrap().source.action = FIREFLY_LINKED_ACTION;
        family.rows.get_mut(&3).unwrap().state.linked_entity_index = 4;
        family.submit_damage(3, 7, 1);
        family
            .visit(3, &Flat, position, 0, 100, true, &[3, 4])
            .unwrap();
        assert_eq!(family.rows[&3].source.life, 53);
        for slot in [3, 4] {
            assert_eq!(family.rows[&slot].source.action, FIREFLY_ATTACK_ACTION);
            assert_eq!(family.rows[&slot].source.word_0x96_150, 1);
            assert_eq!(family.rows[&slot].state.linked_entity_index, 0);
        }
    }
}
