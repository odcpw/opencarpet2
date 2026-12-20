//! Bind independent authored Archer actors to the shared source callbacks.
use crate::combat::actors::{DamageMailboxMut, DamageWriter};
use crate::native_world::creatures::archer::{
    self, ARCHER_ACTION, ARCHER_ACTION_ATTACK, ARCHER_ACTION_ATTACK_VISUAL, ARCHER_ACTION_HIT,
    ARCHER_ACTION_IDLE_VISUAL, ARCHER_ACTION_KILL, ARCHER_ACTION_LINK, ARCHER_ACTION_STATIONARY,
    ArcherActionContext, ArcherActionEffects, ArcherOrigin, ArcherRelation, ArcherStageState,
    ArcherTarget, ArcherVisualBindings,
};
use crate::native_world::{ArcherRuntime, ImportedCreature};
use crate::{FlightWorld, Position};
use std::collections::BTreeMap;

/// The runtime family retains exactly one source row and its model-specific
/// state per slot; allocation and map linkage remain with the mission owner.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Archers(pub BTreeMap<u16, ArcherRecord>);
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct ArcherRecord {
    pub source: ImportedCreature,
    pub state: ArcherRuntime,
}
#[derive(Debug)]
pub(super) struct ArcherVisit {
    pub effects: ArcherActionEffects,
    /// The current source death conversion, published before hide/reclaim.
    pub death: Option<(Position, i16, i32)>,
}

impl ArcherRecord {
    fn target(&self) -> ArcherTarget {
        let s = &self.source;
        ArcherTarget {
            entity_index: s.source_entity_index,
            class: 5,
            model: s.model,
            action: s.action,
            active: s.active && s.drawing_enabled,
            life: s.life,
            control_flags: self.state.control_flags,
            minimum_speed: s.minimum_speed,
            maximum_speed: s.maximum_speed,
            actual_speed: s.actual_speed,
            dword_0x10: s.dword_0x10,
            word_0x248: 0,
            word_0x32: self.state.word_0x32,
            word_0x96_150: s.word_0x96_150,
            position: s.position,
        }
    }
    fn relation(&self) -> ArcherRelation {
        ArcherRelation {
            slot: self.source.source_entity_index,
            target: self.target(),
            source_id: self.state.entity_id,
            parent: 0,
            stage_index: self.state.stage.index,
            stage_mode: self.state.stage.mode,
            stage_relation: self.state.stage.relation,
            attacker: self.source.word_0x26,
            yaw: self.source.yaw,
            roll: self.source.roll,
            half_width: self.source.shift_rot_x,
            frozen_class5_member: true,
        }
    }
}

impl Archers {
    pub fn insert(
        &mut self,
        slot: u16,
        generation: u32,
        position: Position,
        max_life: i32,
        global_rng: u32,
    ) -> Result<(), String> {
        if slot == 0 || max_life <= 0 || self.0.contains_key(&slot) {
            return Err("invalid or repeated Archer slot".into());
        }
        let packet = archer::spawn_archer(
            slot,
            slot.wrapping_add(global_rng as u16),
            slot,
            slot as u8,
            position,
            max_life,
            archer::ArcherSpawnBinding { descriptor: 75, idle: 0 },
        );
        let source = packet.into_class5_source();
        let state = ArcherRuntime {
            source_entity_index: slot,
            entity_id: slot,
            origin: ArcherOrigin::InitialPackage,
            slot_generation: generation,
            word_0x32: 0,
            word_0x34: 0,
            descriptor_index: packet.descriptor_index,
            byte_0x38: packet.byte_0x38,
            xtype: packet.xtype,
            pending_damage: 0,
            last_child_root_phase: 0,
            control_flags: 12,
            xsubtype: u8::MAX,
            stage: ArcherStageState::default(),
            proximity_delay: 0,
        };
        self.0.insert(slot, ArcherRecord { source, state });
        Ok(())
    }

    /// Source prepass runs before the numeric actor cursor, with frozen family
    /// membership. Authored v1 has no StageVar routes.
    pub fn begin_turn(&mut self, player: Position) {
        for row in self
            .0
            .values_mut()
            .filter(|row| row.source.active && row.source.drawing_enabled)
        {
            archer::advance_archer_proximity(&mut row.source, &mut row.state, player);
        }
    }

    pub fn submit_damage(&mut self, slot: u16, attacker: u16, damage: i32) -> bool {
        let Some(row) = self.0.get_mut(&slot) else {
            return false;
        };
        if !row.source.active || attacker == 0 || attacker == slot || damage <= 0 {
            return false;
        }
        DamageMailboxMut::new(
            &mut row.state.pending_damage,
            &mut row.source.pending_word_0x62,
        )
        .submit(damage, attacker, DamageWriter::Ordinary)
    }

    pub fn visit(
        &mut self,
        slot: u16,
        terrain: &dyn FlightWorld,
        player: Position,
        player_life: i32,
    ) -> Option<ArcherVisit> {
        let players = [ArcherTarget {
            entity_index: super::PLAYER,
            class: 3,
            model: 0,
            action: 0,
            active: true,
            life: player_life,
            control_flags: 12,
            minimum_speed: 0,
            maximum_speed: 0,
            actual_speed: 0,
            dword_0x10: 0,
            word_0x248: 0,
            word_0x32: 0,
            word_0x96_150: 0,
            position: player,
        }];
        let peers = self
            .0
            .values()
            .filter(|row| row.source.active && row.source.drawing_enabled)
            .map(ArcherRecord::target)
            .collect::<Vec<_>>();
        let mut relations = self
            .0
            .values()
            .filter(|row| row.source.active && row.source.drawing_enabled)
            .map(ArcherRecord::relation)
            .collect::<Vec<_>>();
        relations.insert(
            0,
            ArcherRelation {
                slot: super::PLAYER,
                target: players[0],
                source_id: super::PLAYER,
                parent: 0,
                stage_index: 0,
                stage_mode: 0,
                stage_relation: 0,
                attacker: 0,
                yaw: 0,
                roll: 0,
                half_width: 128,
                frozen_class5_member: false,
            },
        );
        let row = self.0.get_mut(&slot)?;
        let source = &mut row.source;
        let state = &mut row.state;
        let target = relations
            .iter()
            .find(|relation| relation.slot == source.word_0x96_150)
            .map(|relation| relation.target);
        let mut context = ArcherActionContext {
            terrain,
            visuals: ArcherVisualBindings {
                idle: 0,
                attack_primary: 1,
                attack_secondary: 2,
            },
            control_flags: state.control_flags,
            pending_damage: state.pending_damage,
            linked_head: state.word_0x34,
            linked: &[],
            target,
            entities: &players,
            fallback_entities: &[],
            peers: &peers,
            relations: &relations,
            stage: state.stage,
            stage_runtime: None,
        };
        let mut word_0x32 = state.word_0x32;
        let mut death = None;
        let effects = match source.action {
            ARCHER_ACTION_STATIONARY => {
                archer::step_archer_action32(source, &mut word_0x32, &mut context)
            }
            ARCHER_ACTION => archer::step_archer_action33(source, &mut word_0x32, &mut context),
            ARCHER_ACTION_ATTACK => archer::step_archer_action34(source, &mut context),
            ARCHER_ACTION_LINK => {
                archer::step_archer_action35(source, &mut word_0x32, &mut context)
            }
            ARCHER_ACTION_HIT => {
                archer::step_archer_action36(source);
                ArcherActionEffects::default()
            }
            ARCHER_ACTION_KILL => {
                if source.source_byte_3e & 7 == 0 {
                    if source.mana > 0 {
                        source.entity_rng =
                            crate::world::rng::next_rng16(source.entity_rng);
                    }
                    death = Some((source.position, source.yaw, source.mana));
                    source.drawing_enabled = false;
                }
                ArcherActionEffects::default()
            }
            ARCHER_ACTION_IDLE_VISUAL => archer::step_archer_action39(source, &mut context),
            // Action 38 is an empty source callback, not an error and not a
            // visit that advances the Archer-local action phase.
            ARCHER_ACTION_ATTACK_VISUAL => {
                return Some(ArcherVisit {
                    effects: ArcherActionEffects::default(),
                    death: None,
                });
            }
            _ => return None,
        };
        if let Some(visual) = effects.visual {
            state.xtype = visual.xtype;
            state.xsubtype = visual.xsubtype;
        }
        state.control_flags = context.control_flags;
        state.stage = context.stage;
        state.word_0x32 = word_0x32;
        state.pending_damage = context.pending_damage;
        source.source_byte_3e = source.source_byte_3e.wrapping_add(1);
        source.phase = source.phase.wrapping_add(1);
        if let Some(peer) = effects.peer_update
            && let Some(row) = self.0.get_mut(&peer.entity_index)
        {
            row.source.action = peer.action;
            row.source.word_0x96_150 = peer.word_0x96_150;
            row.state.word_0x32 = peer.word_0x32;
        }
        Some(ArcherVisit { effects, death })
    }
}

impl Archers {
    pub fn hash_source_state(&self, hash: &mut sha2::Sha256) {
        use sha2::Digest;
        for row in self.0.values() {
            let s = &row.source;
            macro_rules! fields { ($($name:ident),* $(,)?) => { $(hash.update(s.$name.to_le_bytes());)* }; }
            fields!(
                source_entity_index,
                entity_rng,
                authored_index,
                model,
                action,
                minimum_speed,
                maximum_speed,
                actual_speed,
                max_life,
                life,
                mana,
                max_mana,
                subspell_index,
                dword_0x10,
                pending_word_0x62,
                word_0x26,
                word_0x24,
                byte_0x3b,
                word_0x96_150,
                byte_0x46_70,
                particle_index,
                source_byte_3e,
                source_byte_39,
                yaw,
                pitch,
                roll,
                fov,
                shift_rot_x,
                shift_rot_y,
                phase
            );
            hash.update(s.position.x.to_le_bytes());
            hash.update(s.position.y.to_le_bytes());
            hash.update(s.position.z.to_le_bytes());
            hash.update([s.drawing_enabled as u8, s.active as u8]);
            row.state.hash_source_state(hash);
        }
    }
}

/// Complete deterministic state of one source arrow, including lifecycle and
/// generation; parent mission feeds this into its replay receipt.
pub(super) fn hash_arrow(
    hash: &mut sha2::Sha256,
    a: &crate::native_world::ArcherProjectile,
) {
    use sha2::Digest;
    macro_rules! fields { ($($name:ident),* $(,)?) => { $(hash.update(a.$name.to_le_bytes());)* }; }
    fields!(
        source_entity_index,
        entity_id,
        entity_rng,
        parent_entity_index,
        parent_entity_id,
        slot_generation,
        word_0x32,
        word_0x34,
        word_0x24,
        pending_word_0x62,
        word_0x26,
        word_0x96,
        dword_0x10,
        source_class,
        model,
        action,
        minimum_speed,
        maximum_speed,
        actual_speed,
        max_life,
        life,
        subspell_index,
        particle_index,
        collision_half_width,
        collision_vertical_offset,
        collision_half_height,
        control_flags,
        xtype,
        xsubtype,
        yaw,
        pitch,
        roll,
        fov,
        shift_rot_x,
        shift_rot_y,
        source_byte_3e,
        phase
    );
    hash.update(a.position.x.to_le_bytes());
    hash.update(a.position.y.to_le_bytes());
    hash.update(a.position.z.to_le_bytes());
    hash.update([a.drawing_enabled as u8, a.active as u8]);
}

/// The same map-cell traversal as the MC2 source adapter, over the shared
/// authored map index. The caller provides live target projections and owns
/// the global RNG draw and publication of the returned effects.
pub(super) fn visit_arrow(
    arrow: &mut crate::native_world::ArcherProjectile,
    terrain: &dyn FlightWorld,
    map: &crate::renderable_map_chain::RenderableMapChains,
    targets: &[archer::ArrowCollisionTarget],
    owner_class_model: Option<(u8, u8)>,
    launch_rng: Option<u32>,
) -> archer::ArcherArrowEffects {
    let ordered = archer::ordered_arrow_candidates(map, arrow, targets);
    archer::step_archer_arrow(arrow, terrain, &ordered, owner_class_model, launch_rng)
}

/// Publish the source arrow's area-damage mailbox writes in map traversal
/// order, using the projectile's collision shape and original class selector.
pub(super) fn apply_arrow_pulse(
    impact: archer::ArcherArrowImpact,
    xtype: u8,
    xsubtype: u8,
    shape: (i16, i16, i16),
    map: &crate::renderable_map_chain::RenderableMapChains,
    targets: &[archer::ArrowCollisionTarget],
    player_damage: &mut i32,
    player_attacker: &mut u16,
    goats: &mut crate::goat::GoatFamily,
    bees: &mut super::bees::Bees,
    archers: &mut Archers,
    skeletons: &mut super::skeletons::Skeletons,
    cave_creatures: &mut super::cave_creatures::CaveCreatures,
    fireflies: &mut super::fireflies::Fireflies,
    houses: &mut super::house::Houses,
    dragons: &mut super::dragons::Dragons,
) {
    let radius = (i32::from(shape.0) + 255) / 256;
    let offsets = (-radius..=radius)
        .flat_map(|y| (-radius..=radius).map(move |x| (x as i8, y as i8)))
        .collect::<Vec<_>>();
    let ordered = crate::renderable_map_chain::search::source_map_search_slots(map, impact.position, &offsets);
    for slot in ordered {
        let Some(entry) = targets
            .iter()
            .find(|entry| entry.target.source_slot == slot)
        else {
            continue;
        };
        let target = entry.target;
        if target.source_id == impact.owner
            || entry.control_flags & 8 == 0
            || !(xtype == u8::MAX
                || (xtype == target.class && (xsubtype == u8::MAX || xsubtype == target.model)))
            || !crate::combat::collision::source_entities_overlap(
                impact.position,
                shape.0,
                shape.1,
                shape.2,
                target.position,
                target.half_width,
                target.vertical_offset,
                target.half_height,
            )
        {
            continue;
        }
        if slot == super::PLAYER {
            DamageMailboxMut::new(player_damage, player_attacker).submit(
                i32::from(impact.damage),
                impact.owner,
                DamageWriter::Ordinary,
            );
        } else if dragons.roots.contains_key(&slot) || dragons.parts.contains_key(&slot) {
            dragons.submit_damage(slot, impact.damage, impact.owner);
        } else if houses.rows.contains_key(&slot) {
            houses.submit_damage(slot, impact.damage, impact.owner);
        } else if fireflies.rows.contains_key(&slot) {
            fireflies.submit_damage(slot, i32::from(impact.damage), impact.owner);
        } else if archers.0.contains_key(&slot) {
            archers.submit_damage(slot, impact.owner, i32::from(impact.damage));
        } else if skeletons.0.contains_key(&slot) {
            skeletons.submit_damage(slot, impact.owner, i32::from(impact.damage));
        } else if cave_creatures.rows.contains_key(&slot) {
            cave_creatures.submit_damage(
                slot, i32::from(impact.damage), impact.owner, DamageWriter::Ordinary,
            );
        } else if bees.0.contains_key(&slot) {
            bees.submit_damage(slot, impact.damage, impact.owner);
        } else {
            goats.submit_source_damage(slot, impact.damage, impact.owner);
        }
    }
}
