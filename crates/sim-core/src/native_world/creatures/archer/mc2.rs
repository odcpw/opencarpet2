//! Reachable Level 2 class-5/model-4 Archer family.
//!
//! The pinned source calls this family `AddArchers_4BA10` and dispatches its
//! live root through actions 33, 34, and 35.  Action 34's `sub_1CCE0`
//! callback allocates a class-9/model-13 child.  The enclosing economy owns
//! the shared source arena, hash, reset, and dispatch carrier; this file owns
//! the source-exact action packet and typed constructor helpers used by it.

use crate::campaign::source_arena::SourceArena;
use crate::campaign::source_arena::{
    CreatureRootOrigin, CreatureRuntimeIdentity, CreatureRuntimeRole, SourceEntityHandle,
};
use crate::combat::actors::{DamageMailboxMut, DamageWriter, awards_creature_kill, inherit_killer};
use crate::level_definition::CreatureKind;
use crate::world::settlement::HouseResidentRequest;
pub(crate) use crate::native_world::creatures::archer::*;
use crate::native_world::{
    ArcherRuntime, ArenaObjectKind, ENTITY_DRAW_DISABLED_BIT, EntitySnapshot, ImportedCreature,
    ParticleParameter, RuntimeRelation, RuntimeSnapshot, SessionTerrain, SourceAudioCallTag, WorldObjectState,
    economy, next_rng16, mark_source_audio_call,
};
use crate::{FlightWorld, Position, renderable_map_chain::RenderableMapSeed};

struct Mc2ArcherAssets {
    descriptor: u16,
    visuals: ArcherVisualBindings,
    arrow: u16,
}

const MC2_ARCHER_ASSETS: Mc2ArcherAssets = Mc2ArcherAssets {
    descriptor: 75,
    visuals: ArcherVisualBindings {
        idle: 0,
        attack_primary: 206,
        attack_secondary: 1,
    },
    arrow: 195,
};
pub(crate) const ARCHER_CHILD_PARTICLE_INDEX: u16 = MC2_ARCHER_ASSETS.arrow;

pub(crate) fn validate_dynamic_carrier(
    source_slot: u16,
    kind: ArenaObjectKind,
) -> std::result::Result<(), String> {
    if kind != ArenaObjectKind::AuthoredClass5 {
        return Err(format!(
            "Archer source slot {source_slot} has incompatible arena kind {kind:?}"
        ));
    }
    Ok(())
}

impl ArcherStageRuntime for RuntimeSnapshot {
    fn descriptor(&self, index: u8) -> Option<ArcherStageDescriptor> {
        let row = self
            .stage_variables
            .get(usize::from(index))
            .filter(|_| index != 0)?;
        let scalar = match row.relation {
            RuntimeRelation::AxisScalar(value) => value,
            _ => 0,
        };
        let actor = match row.relation {
            RuntimeRelation::LiveEntity(slot) | RuntimeRelation::LiveEntityIndex(slot) => slot,
            _ => 0,
        };
        Some(ArcherStageDescriptor {
            kind: row.kind as u8,
            flags: row.flags as u8,
            next: row.word_2 as u8,
            point: Position {
                x: scalar as u16,
                y: (scalar >> 16) as u16,
                z: 0,
            },
            actor,
            model: scalar as u8,
            scalar: scalar as u16,
        })
    }

    fn bind(&mut self, index: u8) -> Option<ArcherStageDescriptor> {
        let descriptor = self.descriptor(index)?;
        let phase = (self.stage_variables[usize::from(index)].word_2 >> 8) as u8 & 3;
        if !self.advance_stage_variable_counter(index) {
            return None;
        }
        let reject = match descriptor.flags & 0x60 {
            0x20 => phase == 3,
            0x40 => phase & 1 != 0,
            0x60 => phase != 0,
            _ => false,
        };
        (!reject).then_some(descriptor)
    }

    fn rearm_model_relations(&mut self) {
        let active_count = usize::from(self.active_stage_variable_count());
        for (index, row) in self
            .stage_variables
            .iter_mut()
            .enumerate()
            .skip(1)
            .take(active_count)
        {
            if matches!(row.kind, 3 | 4 | 5 | 8 | 9) && row.flags as u8 & 6 == 6 {
                row.flags = (row.flags as u8 & !4) as i8;
                self.bytes[392 + index * 12 + 1] = row.flags as u8;
            }
        }
    }
}

/// Project the live typed Archer into the fields read by the Alliance impact.
/// This value is temporary; the typed source and stage remain authoritative.
pub(crate) fn alliance_projection(arena: &SourceArena, slot: u16) -> Option<EntitySnapshot> {
    let handle = arena.handle(slot)?;
    if !matches!(arena.resolve(handle), Some(crate::campaign::source_arena::SourceEntityView::Dynamic(
        crate::native_world::ArenaObjectKind::AuthoredClass5
    ))) {
        return None;
    }
    let source = arena.authored_class5().iter().find(|row| {
        row.active && row.source_entity_index == slot && row.model == ARCHER_MODEL
    })?;
    let state = arena.authored_class5_archer().iter().find(|row| {
        row.source_entity_index == slot && row.slot_generation == handle.generation
    })?;
    let mut row = arena.entities.get(usize::from(slot))?.clone();
    row.active = true;
    row.record[2] = 1;
    row.source_id = state.entity_id;
    row.record[30..32].copy_from_slice(&state.entity_id.to_le_bytes());
    row.class = 5;
    row.model = ARCHER_MODEL;
    row.record[67] = 5;
    row.record[68] = ARCHER_MODEL;
    row.set_source_action(source.action);
    row.set_position(source.position);
    row.set_life(source.life);
    row.set_control_flags((state.control_flags & !0x400) | if source.drawing_enabled { 0 } else { 0x400 });
    row.record[44..46].copy_from_slice(&state.stage.parent.to_le_bytes());
    row.record[50..52].copy_from_slice(&state.stage.remaining.to_le_bytes());
    row.record[52..54].copy_from_slice(&state.stage.duration.to_le_bytes());
    row.record[76] = state.stage.index;
    row.record[77] = state.stage.mode;
    row.record[78..80].copy_from_slice(&state.stage.relation.to_le_bytes());
    row.record[154..156].copy_from_slice(&source.word_0x96_150.to_le_bytes());
    Some(row)
}

/// Commit a successful source impact only to the exact projected incarnation.
pub(crate) fn apply_alliance_takeover(
    arena: &mut SourceArena,
    child: SourceEntityHandle,
    row: &EntitySnapshot,
    parent: Option<SourceEntityHandle>,
) -> Result<bool, String> {
    let slot = child.source_slot;
    if row.index != slot || (row.class, row.model) != (5, ARCHER_MODEL)
        || row.record[76] != 0 || row.record[77] != 14
        || arena.handle(slot) != Some(child)
        || alliance_projection(arena, slot).is_none_or(|current| current.source_id != row.source_id)
    {
        return Ok(false);
    }
    let parent_slot = u16::from_le_bytes([row.record[44], row.record[45]]);
    let bound_parent = parent.filter(|handle| handle.source_slot == parent_slot)
        .or_else(|| (parent_slot != 0).then(|| SourceEntityHandle {
            source_slot: parent_slot, generation: arena.slot_generation(parent_slot),
        }));
    if let Some(parent) = bound_parent {
        if !arena.bind_carried_creature_parent(child, parent) {
            return Err(format!("Alliance Archer {slot} lost its parent binding"));
        }
    }
    let source = arena.objects.authored_class5.iter_mut().find(|source| {
        source.active && source.source_entity_index == slot && source.model == ARCHER_MODEL
    }).ok_or_else(|| format!("Alliance Archer {slot} lost its typed source"))?;
    source.action = row.action;
    source.word_0x96_150 = row.source_word_96();
    let state = arena.objects.authored_class5_archer.iter_mut().find(|state| {
        state.source_entity_index == slot && state.slot_generation == child.generation
    }).ok_or_else(|| format!("Alliance Archer {slot} lost its stage"))?;
    state.stage.parent = parent_slot;
    state.stage.remaining = i16::from_le_bytes([row.record[50], row.record[51]]);
    state.stage.duration = i16::from_le_bytes([row.record[52], row.record[53]]);
    state.stage.index = row.record[76];
    state.stage.mode = row.record[77];
    state.stage.relation = u16::from_le_bytes([row.record[78], row.record[79]]);
    Ok(true)
}

/// Resolve live dynamic occupants before the immutable reset row at the same
/// slot. This is also the target view used by the ordinary Archer callbacks.
pub(crate) fn target_in_arena(arena: &SourceArena, slot: u16) -> Option<ArcherTarget> {
    if slot == 0 {
        return None;
    }
    let rows = RelationSources {
        defender: arena
            .castle_defenders()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot),
        actor: arena
            .authored_class5()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot),
        archer: arena
            .authored_class5_archer()
            .iter()
            .find(|row| row.source_entity_index == slot),
        firefly: arena
            .authored_fireflies()
            .iter()
            .find(|row| row.source_entity_index == slot),
        model45: arena
            .authored_model45()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot),
        bee: arena
            .bee_creatures()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot),
        ..Default::default()
    };
    resolve_target(arena, slot, &rows, || {
        arena.objects.live_arena_kind(slot).is_some()
    })
}

// Index the borrowed carriers for one immutable callback. The first active
// occupant and the first retained relation can differ at a recycled address.
#[derive(Clone, Copy, Default)]
struct RelationSources<'a> {
    active: bool,
    dynamic: bool,
    defender: Option<&'a super::super::creature_15::CastleDefenderState>,
    actor: Option<&'a ImportedCreature>,
    retained: Option<&'a ImportedCreature>,
    archer: Option<&'a ArcherRuntime>,
    firefly: Option<&'a crate::native_world::AuthoredFireflyRuntime>,
    model45: Option<&'a crate::native_world::AuthoredModel45Source>,
    bee: Option<&'a crate::native_world::BeeCreatureRuntime>,
}

fn resolve_target(
    arena: &SourceArena,
    slot: u16,
    rows: &RelationSources<'_>,
    replaced: impl FnOnce() -> bool,
) -> Option<ArcherTarget> {
    if let Some(source) = rows.defender {
        return Some(ArcherTarget {
            entity_index: slot,
            class: 5,
            model: 15,
            action: source.action,
            active: source.active,
            life: source.life,
            control_flags: source.control_flags,
            minimum_speed: source.minimum_speed,
            maximum_speed: source.maximum_speed,
            actual_speed: source.speed,
            dword_0x10: source.source_dword_10,
            word_0x248: 0,
            word_0x32: source.chain_previous_slot,
            word_0x96_150: source.target_sphere_slot,
            position: source.position,
        });
    }
    if let Some(source) = rows.actor {
        let state = rows.archer;
        let firefly = rows.firefly;
        return Some(ArcherTarget {
            entity_index: slot,
            class: 5,
            model: source.model,
            action: source.action,
            active: source.active,
            life: source.life,
            control_flags: state
                .map(|row| row.control_flags)
                .or_else(|| firefly.map(|row| row.control_flags))
                .unwrap_or(0)
                | if source.drawing_enabled {
                    0
                } else {
                    ENTITY_DRAW_DISABLED_BIT
                },
            minimum_speed: source.minimum_speed,
            maximum_speed: source.maximum_speed,
            actual_speed: source.actual_speed,
            dword_0x10: source.dword_0x10,
            word_0x248: 0,
            word_0x32: state.map_or(0, |row| row.word_0x32),
            word_0x96_150: source.word_0x96_150,
            position: source.position,
        });
    }
    if let Some(source) = rows.model45 {
        return Some(ArcherTarget {
            entity_index: slot,
            class: source.source_class,
            model: source.model,
            action: source.action,
            active: source.active,
            life: source.life,
            control_flags: source.control_flags,
            minimum_speed: source.minimum_speed,
            maximum_speed: 0,
            actual_speed: source.actual_speed,
            dword_0x10: source.dword_0x10,
            word_0x248: 0,
            word_0x32: 0,
            word_0x96_150: 0,
            position: source.position,
        });
    }
    if let Some(source) = rows.bee {
        return Some(ArcherTarget {
            entity_index: slot,
            class: source.source_class,
            model: source.model,
            action: source.action,
            active: source.active,
            life: i32::from(source.life),
            control_flags: (source.control_flags & !ENTITY_DRAW_DISABLED_BIT)
                | if source.drawing_enabled {
                    0
                } else {
                    ENTITY_DRAW_DISABLED_BIT
                },
            minimum_speed: source.minimum_speed,
            maximum_speed: source.maximum_speed,
            actual_speed: source.actual_speed,
            dword_0x10: source.dword_0x10,
            word_0x248: 0,
            word_0x32: 0,
            word_0x96_150: source.target_entity_index.unwrap_or(0),
            position: source.position,
        });
    }
    // An imported slot that has been replaced must never shadow its current
    // dynamic occupant, even if that occupant is not a valid Archer target.
    if replaced() {
        return None;
    }
    let entity = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| row.active)?;
    Some(ArcherTarget {
        entity_index: slot,
        class: entity.class,
        model: entity.model,
        action: entity.action,
        active: entity.active,
        life: entity.life,
        control_flags: entity.control_flags,
        minimum_speed: entity.minimum_speed(),
        maximum_speed: i16::from_le_bytes([entity.record_bytes()[138], entity.record_bytes()[139]]),
        actual_speed: entity.actual_speed,
        dword_0x10: entity.source_dword_10(),
        word_0x248: 0,
        word_0x32: entity.word_32(),
        word_0x96_150: entity.source_word_96(),
        position: entity.position,
    })
}

pub(crate) fn relations_in_arena(arena: &SourceArena) -> Vec<ArcherRelation> {
    let mut slots = super::super::target_rows::SlotTable::<RelationSources>::default();
    for row in arena.entities.iter().filter(|row| row.active) {
        slots.at(row.index).active = true;
    }
    arena
        .objects
        .for_each_live_arena_slot(|slot, _| slots.at(slot).dynamic = true);
    for row in arena.castle_defenders().iter().filter(|row| row.active) {
        slots
            .at(row.source_entity_index)
            .defender
            .get_or_insert(row);
    }
    for row in arena.authored_class5() {
        let sources = slots.at(row.source_entity_index);
        sources.retained.get_or_insert(row);
        if row.active {
            sources.actor.get_or_insert(row);
        }
    }
    for row in arena.authored_class5_archer() {
        slots.at(row.source_entity_index).archer.get_or_insert(row);
    }
    for row in arena.authored_fireflies() {
        slots.at(row.source_entity_index).firefly.get_or_insert(row);
    }
    for row in arena.authored_model45().iter().filter(|row| row.active) {
        slots.at(row.source_entity_index).model45.get_or_insert(row);
    }
    for row in arena.bee_creatures().iter().filter(|row| row.active) {
        slots.at(row.source_entity_index).bee.get_or_insert(row);
    }
    slots
        .into_slots()
        .filter_map(|(slot, rows)| {
            if slot == 0 || !(rows.active || rows.dynamic) {
                return None;
            }
            let target = resolve_target(arena, slot, &rows, || rows.dynamic)?;
            if let Some(source) = rows.defender {
                return Some(ArcherRelation {
                    slot,
                    target,
                    source_id: source.id_entity_index,
                    parent: source.stage.parent,
                    stage_index: source.stage.index,
                    stage_mode: source.stage.mode,
                    stage_relation: source.stage.relation,
                    attacker: source.damage_attacker_entity_index,
                    yaw: source.yaw as i16,
                    roll: source.roll as i16,
                    half_width: source.shift_rot_x,
                    frozen_class5_member: false,
                });
            }
            // Bee and Firefly actors keep their live Alliance fields in
            // family state, not the retained reset row at this address.
            // sub_1E9C0 consults these fields before attacking a sibling.
            if let Some(source) = rows.bee {
                return Some(ArcherRelation {
                    slot,
                    target,
                    source_id: source.entity_id,
                    parent: source.parent_entity_index,
                    stage_index: source.stage_var1,
                    stage_mode: source.stage_var2,
                    stage_relation: source.stage_relation,
                    attacker: source.damage_attacker_entity_index,
                    yaw: source.yaw,
                    roll: source.roll,
                    half_width: source.shift_rot_x as i16,
                    frozen_class5_member: false,
                });
            }
            if let Some(source) = rows.retained {
                if let Some(state) = rows.firefly {
                    return Some(ArcherRelation {
                        slot,
                        target,
                        source_id: state.entity_id,
                        parent: state.parent_entity_index,
                        stage_index: state.stage_var1,
                        stage_mode: state.stage_var2,
                        stage_relation: state.stage_relation,
                        attacker: source.word_0x26,
                        yaw: source.yaw,
                        roll: source.roll,
                        half_width: source.shift_rot_x,
                        frozen_class5_member: false,
                    });
                }
                let state = rows.archer;
                let stage = state.map_or(ArcherStageState::default(), |row| row.stage);
                return Some(ArcherRelation {
                    slot,
                    target,
                    source_id: state.map_or(slot, |row| row.entity_id),
                    parent: stage.parent,
                    stage_index: stage.index,
                    stage_mode: stage.mode,
                    stage_relation: stage.relation,
                    attacker: source.word_0x26,
                    yaw: source.yaw,
                    roll: source.roll,
                    half_width: source.shift_rot_x,
                    frozen_class5_member: false,
                });
            }
            let raw = arena.entities.get(usize::from(slot))?;
            let record = raw.record_bytes();
            Some(ArcherRelation {
                slot,
                target,
                source_id: raw.source_id,
                parent: u16::from_le_bytes([record[44], record[45]]),
                stage_index: record[76],
                stage_mode: record[77],
                stage_relation: u16::from_le_bytes([record[78], record[79]]),
                attacker: raw.word_26(),
                yaw: raw.yaw,
                roll: raw.source_roll(),
                half_width: raw.array_pitch(),
                frozen_class5_member: false,
            })
        })
        .collect()
}

/// Supplement only an Alliance parent pointer when it names a retained free
/// record. General target censuses still contain allocated actors only.
pub(crate) fn alliance_parent_relation(arena: &SourceArena, slot: u16) -> Result<Option<ArcherRelation>, String> {
    let Some(view) = crate::native_world::source_target::read(arena, Default::default(), slot)? else { return Ok(None) };
    let raw = &arena.entities[usize::from(slot)];
    let record = raw.record_bytes();
    Ok(Some(ArcherRelation {
        slot,
        target: ArcherTarget {
            entity_index: slot, class: view.class, model: view.model,
            action: raw.action, active: view.active, life: view.life,
            control_flags: view.control_flags, minimum_speed: raw.minimum_speed(),
            maximum_speed: i16::from_le_bytes([record[138], record[139]]),
            actual_speed: raw.actual_speed, dword_0x10: raw.source_dword_10(),
            word_0x248: 0, word_0x32: raw.word_32(),
            word_0x96_150: view.relations.target.unwrap_or(0), position: view.position,
        },
        source_id: view.source_id, parent: view.relations.parent.unwrap_or(0),
        stage_index: view.relations.stage_index.unwrap_or(0),
        stage_mode: view.relations.stage_mode.unwrap_or(0),
        stage_relation: view.relations.stage_relation.unwrap_or(0),
        attacker: view.relations.attacker.unwrap_or(0), yaw: view.yaw.unwrap_or(0),
        roll: view.roll.unwrap_or(0), half_width: view.collision.map_or(0, |shape| shape.half_width),
        frozen_class5_member: false,
    }))
}

/// Transfer reset-imported Archer records into the same family carrier used
/// by authored/House constructors. No allocation, constructor, RNG draw or
/// incarnation change occurs. The imported row becomes retained input only.
fn adopt_imported_archers(arena: &mut SourceArena) {
    let raw = arena
        .entities
        .iter()
        .filter(|row| row.active && row.class == 5 && row.model == ARCHER_MODEL)
        .filter(|row| {
            !arena
                .authored_class5()
                .iter()
                .any(|root| root.source_entity_index == row.index)
        })
        .cloned()
        .collect::<Vec<_>>();
    for row in raw {
        let record = row.record_bytes();
        let word = |offset| u16::from_le_bytes([record[offset], record[offset + 1]]);
        let source = ImportedCreature {
            source_entity_index: row.index,
            entity_rng: row.entity_rng,
            authored_index: u16::MAX,
            model: row.model,
            action: row.action,
            minimum_speed: row.minimum_speed(),
            maximum_speed: word(138) as i16,
            actual_speed: row.actual_speed,
            max_life: row.max_life,
            life: row.life,
            mana: row.mana,
            max_mana: row.max_mana,
            subspell_index: row.subspell_index,
            dword_0x10: row.source_dword_10(),
            pending_word_0x62: word(102),
            word_0x26: row.word_26(),
            word_0x24: word(40),
            byte_0x3b: row.byte_3b,
            word_0x96_150: row.source_word_96(),
            byte_0x46_70: row.level_gate as u8,
            particle_index: word(94),
            source_byte_3e: row.phase,
            source_byte_39: record[61],
            yaw: row.yaw,
            pitch: row.pitch,
            roll: row.source_roll(),
            fov: row.fov,
            shift_rot_x: row.array_pitch(),
            shift_rot_y: row.array_fov(),
            position: row.position,
            phase: row.phase,
            drawing_enabled: !row.drawing_disabled(),
            active: true,
        };
        let state = ArcherRuntime {
            source_entity_index: row.index,
            entity_id: row.source_id,
            origin: ArcherOrigin::InitialPackage,
            slot_generation: arena.slot_generation(row.index),
            word_0x32: row.word_32(),
            word_0x34: word(56),
            descriptor_index: row.parameter_relation.unwrap_or(MC2_ARCHER_ASSETS.descriptor),
            byte_0x38: record[60],
            xtype: record[69],
            xsubtype: record[70],
            pending_damage: i32::from_le_bytes(
                record[98..102]
                    .try_into()
                    .expect("validated source damage dword"),
            ),
            last_child_root_phase: 0,
            control_flags: row.control_flags,
            proximity_delay: record[62],
            stage: ArcherStageState {
                index: record[76],
                mode: record[77],
                relation: word(78),
                parent: word(44),
                remaining: word(50) as i16,
                duration: word(52) as i16,
            },
        };
        arena.objects.authored_class5.push(source);
        arena.objects.authored_class5_archer.push(state);
        // Keep the map/free-stack untouched. All mutable reads now resolve to
        // the owned typed row before this old package record.
        let old = &mut arena.entities[usize::from(row.index)];
        old.active = false;
        old.record[2] = 0;
    }
}

pub(crate) fn creature_runtime_identity(
    arena: &SourceArena,
    slot: u16,
    initial: &std::collections::BTreeMap<u16, CreatureKind>,
    authored: &std::collections::BTreeMap<u16, CreatureKind>,
    include_retained: bool,
) -> Option<CreatureRuntimeIdentity> {
    let source = arena
        .authored_class5()
        .iter()
        .find(|row| row.source_entity_index == slot && (include_retained || row.active))?;
    let state = arena
        .authored_class5_archer()
        .iter()
        .find(|row| row.source_entity_index == slot)?;
    let origin = match state.origin {
        ArcherOrigin::InitialPackage => {
            if initial.get(&slot) != Some(&CreatureKind::Archer) {
                return None;
            }
            CreatureRootOrigin::InitialPackage
        }
        ArcherOrigin::AuthoredRecord(record) => {
            if authored.get(&record) != Some(&CreatureKind::Archer) {
                return None;
            }
            CreatureRootOrigin::AuthoredRecord {
                authored_record: record,
            }
        }
        ArcherOrigin::HouseSpawn(house_slot) => CreatureRootOrigin::HouseSpawn { house_slot },
    };
    Some(CreatureRuntimeIdentity {
        handle: SourceEntityHandle {
            source_slot: slot,
            generation: state.slot_generation,
        },
        kind: CreatureKind::Archer,
        root_slot: slot,
        role: CreatureRuntimeRole::Root,
        origin,
        raw_model: Some(ARCHER_MODEL),
        living: source.active && source.drawing_enabled && source.life >= 0,
    })
}

pub(crate) fn prepare_archer_source_pass(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    frozen: &[Vec<u16>; 29],
) {
    adopt_imported_archers(arena);
    let players = arena
        .entities
        .iter()
        .filter(|row| row.active && row.class == 3 && row.model == 0 && !row.drawing_disabled())
        .map(|row| row.position)
        .collect::<Vec<_>>();
    let targets = relations_in_arena(arena)
        .into_iter()
        .map(|row| row.target)
        .collect::<Vec<_>>();
    for slot in &frozen[usize::from(ARCHER_MODEL)] {
        let Some(source) = arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == *slot)
        else {
            continue;
        };
        let Some(state) = arena
            .objects
            .authored_class5_archer
            .iter_mut()
            .find(|row| row.source_entity_index == *slot)
        else {
            continue;
        };
        prepass_archer_stage(source, &mut state.stage, runtime, &targets);
        if let Some(player) = crate::native_world::creatures::proximity::nearest_player_position(
            source.position,
            &players,
        ) {
            advance_archer_proximity(source, state, player);
        }
    }
}

pub(crate) fn bind_authored_archer_route(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    slot: u16,
    index: u8,
) {
    let Some(source) = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
    else {
        return;
    };
    let Some(state) = arena
        .objects
        .authored_class5_archer
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
    else {
        return;
    };
    bind_archer_stage(source, &mut state.stage, index, runtime);
}

pub(crate) fn apply_target_in_arena(arena: &mut SourceArena, target: ArcherTarget) {
    if let Some(source) = arena
        .objects
        .authored_model45
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == target.entity_index)
    {
        source.dword_0x10 = target.dword_0x10;
    } else if let Some(source) = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == target.entity_index)
    {
        source.dword_0x10 = target.dword_0x10;
    } else if let Some(source) = arena
        .entities
        .get_mut(usize::from(target.entity_index))
        .filter(|row| row.active)
    {
        source.set_source_dword_10(target.dword_0x10);
    }
}

pub(crate) fn player_target_ticks(arena: &SourceArena, slot: u16) -> u16 {
    arena
        .archer_player_feedback
        .get(&slot)
        .map_or(0, |feedback| feedback.target_ticks)
}

/// Alive, unpaused class-3/model-0 action 0 upkeep, after its flight body.
/// Keep this at the player's actual source visit: an earlier Archer's write
/// decays now, while a later Archer's write remains 200 until the next visit.
pub(crate) fn advance_player_target_ticks(arena: &mut SourceArena, player: u16) {
    if let Some(feedback) = arena.archer_player_feedback.get_mut(&player) {
        feedback.target_ticks = feedback.target_ticks.saturating_sub(1);
    }
}

pub(crate) fn apply_player_effects(
    arena: &mut SourceArena,
    player: u16,
    effects: &ArcherActionEffects,
) {
    if effects.player_alert_entity == Some(player) {
        arena
            .archer_player_feedback
            .entry(player)
            .or_default()
            .target_ticks = 200;
    }
}

pub(crate) fn set_player_alert_ticks(arena: &mut SourceArena, entity_index: u16) {
    arena
        .archer_player_feedback
        .entry(entity_index)
        .or_default()
        .target_ticks = 200;
}

/// Compose the narrow Archer kernel with its actual arena, shared StageVars,
/// frozen target memberships and source effect constructors. Shared roots
/// supply domains and consume the returned player/experience effects.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_source_runtime(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    slot: u16,
    frozen_models: &[Vec<u16>; 29],
    frozen_players: &[u16],
    player_alerts: &[(u16, u16)],
) -> Result<ArcherStepResult, String> {
    let source = arena
        .authored_class5()
        .iter()
        .find(|row| row.active && row.source_entity_index == slot)
        .copied()
        .ok_or_else(|| format!("Archer source slot {slot} is absent"))?;
    let source_generation = arena.slot_generation(slot);
    let state = arena
        .authored_class5_archer()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .copied()
        .ok_or_else(|| format!("Archer slot {slot} has no owned state"))?;
    let mut relations = relations_in_arena(arena);
    if state.stage.mode == 14 {
        let mut pointers = vec![state.stage.parent, source.word_0x96_150, source.word_0x26];
        if let Some(parent) = crate::native_world::source_target::read(arena, Default::default(), state.stage.parent)? {
            pointers.extend([parent.relations.target.unwrap_or(0), parent.relations.attacker.unwrap_or(0)]);
        }
        for pointer in pointers {
            if !relations.iter().any(|row| row.slot == pointer)
                && let Some(relation) = alliance_parent_relation(arena, pointer)?
            {
                relations.push(relation);
            }
        }
    }
    for row in &mut relations {
        row.frozen_class5_member = row.target.class == 5
            && frozen_models
                .get(usize::from(row.target.model))
                .is_some_and(|slots| slots.contains(&row.slot));
        if let Some((_, alert)) = player_alerts.iter().find(|(player, _)| *player == row.slot) {
            row.target.word_0x248 = *alert;
        }
    }
    let resolve = |slot| {
        relations
            .iter()
            .find(|row| row.slot == slot)
            .map(|row| row.target)
    };
    let players = frozen_players
        .iter()
        .filter_map(|slot| resolve(*slot))
        .collect::<Vec<_>>();
    let skeletons = frozen_models[9]
        .iter()
        .filter_map(|slot| resolve(*slot))
        .collect::<Vec<_>>();
    let peers = frozen_models[4]
        .iter()
        .filter_map(|slot| resolve(*slot))
        .collect::<Vec<_>>();
    let mut linked = Vec::new();
    let mut current = state.word_0x34;
    for _ in 0..=arena.authored_class5_archer_children().len() {
        if current == 0 {
            break;
        }
        let Some(child) = arena
            .authored_class5_archer_children()
            .iter()
            .find(|row| row.active && row.source_entity_index == current)
        else {
            break;
        };
        linked.push(ArcherLinkedState {
            entity_index: current,
            next_entity_index: child.word_0x34,
            life: i32::from(child.life),
            current_attacker: child.word_0x26,
        });
        current = child.word_0x34;
    }
    let target = resolve(source.word_0x96_150);
    let context = ArcherActionContext {
        terrain,
        visuals: MC2_ARCHER_ASSETS.visuals,
        control_flags: state.control_flags,
        pending_damage: state.pending_damage,
        linked_head: state.word_0x34,
        linked: &linked,
        target,
        entities: &players,
        fallback_entities: &skeletons,
        peers: &peers,
        relations: &relations,
        stage: state.stage,
        stage_runtime: Some(runtime),
    };
    let mut result = arena
        .objects
        .prepare_archer_source_slot(slot, context, terrain)
        .ok_or_else(|| {
            format!(
                "Archer slot {slot} cannot execute source action {}",
                source.action
            )
        })?;
    if let Some(request) = result.effects.child_request
        && construct_archer_arrow(arena, terrain, request).is_none()
    {
        result.effects.target_feedback_entity = None;
    }
    if let Some(death) = result.death {
        // KillEntity disables the current source only after mana and burst
        // constructors; the kernel's final hidden state is published below.
        arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
            .ok_or_else(|| format!("Archer death lost typed source at slot {slot}"))?
            .drawing_enabled = true;
        if death.mana > 0 {
            crate::world::effects::spawn_death_mana_sphere(
                arena,
                terrain,
                slot,
                death.position,
                death.yaw,
                death.mana,
                death.owner,
            )?;
            // The source clears the address's owner even if NewEvent fails.
            crate::world::effects::clear_replacement_mana_owner(arena, slot)?;
            arena.objects.source_owner.insert(slot, 0);
        }
        // KillEntity reads the current fixed-address parent after its mana
        // allocation, then the shared constructor records the actual birth.
        let current = crate::native_world::source_target::read(
            arena,
            crate::native_world::source_target::Context::default(),
            slot,
        )?
        .ok_or_else(|| format!("Archer death lost source address {slot}"))?;
        let burst = if current.control_flags & 0x10_0000 == 0 {
            crate::world::effects::spawn_death_burst(
                arena,
                terrain,
                particles,
                slot,
                current.position,
                current.source_id,
            )?
        } else {
            None
        };
        // If either allocation replaced the address, KillEntity disables the
        // current raw effect or typed sphere; otherwise the Archer owns hide.
        if !crate::world::effects::hide_birth_replacement(arena, slot, burst)? {
            if arena.slot_generation(slot) != source_generation {
                return Err(format!("Archer death cannot hide replacement at source slot {slot}"));
            }
            arena
                .objects
                .authored_class5
                .iter_mut()
                .find(|row| row.active && row.source_entity_index == slot)
                .ok_or_else(|| format!("Archer death lost typed source at slot {slot}"))?
                .drawing_enabled = false;
        }
    }
    if result.effects.target_dword_0x10_incremented
        && let Some(target) = result.target
    {
        apply_target_in_arena(arena, target);
    }
    if result.effects.expire_effect {
        let position = arena
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .map_or(source.position, |row| row.position);
        if result.effects.summon_expire_effect {
            crate::world::effects::summon_expiry::spawn_visual(
                arena, terrain, position, particles,
            )?;
        }
        crate::world::effects::allocate(
            arena,
            terrain,
            sim_definition::adapter::mc2_effect_definition(
                crate::level_definition::EffectKind::Impact,
            ),
            position,
            particles,
        )?;
    }
    // NewEvent can overwrite a source address. Only the original incarnation
    // may receive this family's epilogue after its constructors have run.
    if arena.slot_generation(slot) == state.slot_generation
        && let Some(source) =
            arena.objects.authored_class5.iter_mut().find(|row| {
                row.active && row.source_entity_index == slot && row.model == ARCHER_MODEL
            })
    {
        source.source_byte_3e = source.source_byte_3e.wrapping_add(1);
        source.phase = source.phase.wrapping_add(1);
    }
    Ok(result)
}

/// AddArchers through NewEvent's frozen replacement cursor, including the old
/// terrain cell's head publication. The initializer owns the constructor RNG.
pub(crate) fn construct_campaign_archer(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    authored_index: u16,
    position: Position,
    max_life: i32,
) -> Option<ImportedCreature> {
    if max_life <= 0 {
        return None;
    }
    let slot = arena.allocate_source_slot_with_terrain(terrain)?;
    let source = arena.objects.initialize_campaign_archer(
        slot,
        authored_index,
        position,
        max_life,
        Some(terrain),
    )?;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, true, false)
        .expect("canonical Archer constructor retains its valid source slot");
    Some(source)
}

#[cfg(test)]
std::thread_local! {
    static ARCHER_ARROW_LAUNCH_RECEIPTS:
        std::cell::RefCell<Vec<(SourceEntityHandle, SourceEntityHandle)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn take_archer_arrow_launch_receipts() -> Vec<(SourceEntityHandle, SourceEntityHandle)> {
    ARCHER_ARROW_LAUNCH_RECEIPTS.with(|receipts| std::mem::take(&mut *receipts.borrow_mut()))
}

fn construct_archer_arrow(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    request: ArcherChildRequest,
) -> Option<ArcherChildPacket> {
    if !arena.authored_class5().iter().any(|source| {
        source.active
            && source.model == ARCHER_MODEL
            && source.source_entity_index == request.parent_entity_index
    }) {
        return None;
    }
    #[cfg(test)]
    let parent_handle = arena.handle(request.parent_entity_index);
    let slot = arena.allocate_source_slot_with_terrain(terrain)?;
    let packet = arena
        .objects
        .initialize_class9_model13_child(slot, request, false)?;
    crate::world::effects::sync_position(arena, terrain, slot, packet.position, true, false)
        .expect("canonical Archer arrow retains its valid source slot");
    #[cfg(test)]
    if let (Some(parent), Some(child)) = (parent_handle, arena.handle(slot)) {
        ARCHER_ARROW_LAUNCH_RECEIPTS.with(|receipts| receipts.borrow_mut().push((parent, child)));
    }
    Some(packet)
}

/// Group-20 authored Archer rows, in owner package/source order.
pub(crate) const ARCHER_AUTHORED_ROWS: [u16; 4] = [232, 233, 234, 235];

#[must_use]
pub(crate) fn is_authored_archer_row(authored_index: u16) -> bool {
    ARCHER_AUTHORED_ROWS.contains(&authored_index)
}

/// The complete `AddArchers_4BA10` source packet before projection into the
/// pre-existing class-5 root carrier.  `source_byte_39` is not decorative:
/// descriptor row 75 uses it as the first cadence countdown, so dropping it
/// changes the first target/child callback after construction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ArcherConstructorPayload {
    pub(crate) source_entity_index: u16,
    pub(crate) entity_rng: u16,
    pub(crate) authored_index: u16,
    pub(crate) source_class: u8,
    pub(crate) model: u8,
    pub(crate) action: u8,
    pub(crate) minimum_speed: i16,
    pub(crate) maximum_speed: i16,
    pub(crate) actual_speed: i16,
    pub(crate) max_life: i32,
    pub(crate) life: i32,
    pub(crate) mana: i32,
    pub(crate) max_mana: i32,
    pub(crate) subspell_index: u16,
    pub(crate) initial_dword_0x10: i32,
    pub(crate) dword_0x10: i32,
    pub(crate) byte_0x38: u8,
    pub(crate) descriptor_index: u16,
    pub(crate) source_byte_39: u8,
    pub(crate) xtype: u8,
    pub(crate) source_byte_3e: u8,
    pub(crate) particle_index: u16,
    pub(crate) yaw: i16,
    pub(crate) pitch: i16,
    pub(crate) roll: i16,
    pub(crate) fov: i16,
    pub(crate) shift_rot_x: i16,
    pub(crate) shift_rot_y: i16,
    pub(crate) position: Position,
    pub(crate) phase: u8,
    pub(crate) drawing_enabled: bool,
    pub(crate) active: bool,
}

/// Reproduce the ordered writes in `AddArchers_4BA10` after `NewEvent_4A050`.
/// `initial_rng` is the value installed by `NewEvent`; the constructor's one
/// LCG draw supplies the body orientation. `SetEntityIndexAndRot(0)` writes
/// the separate array_0x52 collision dimensions, not these body angles.
#[must_use]
pub(crate) fn archer_constructor_payload(
    source_entity_index: u16,
    initial_rng: u16,
    authored_index: u16,
    source_byte_3e: u8,
    position: Position,
    max_life: i32,
) -> ArcherConstructorPayload {
    let entity_rng = next_rng16(initial_rng);
    let orientation = (entity_rng & 0x7ff) as i16 - 1;
    let source_byte_39 = ARCHER_DESCRIPTOR_CADENCE
        .wrapping_sub(source_byte_3e % ARCHER_DESCRIPTOR_CADENCE)
        .wrapping_add(4);
    ArcherConstructorPayload {
        source_entity_index,
        entity_rng,
        authored_index,
        source_class: ARCHER_SOURCE_CLASS,
        model: ARCHER_MODEL,
        action: ARCHER_ACTION,
        minimum_speed: ARCHER_MINIMUM_SPEED,
        maximum_speed: ARCHER_MAXIMUM_SPEED,
        actual_speed: ARCHER_MINIMUM_SPEED,
        max_life,
        life: max_life,
        mana: max_life >> 1,
        max_mana: ARCHER_MAX_MANA,
        subspell_index: ARCHER_SUBSPELL_INDEX,
        initial_dword_0x10: i32::from(source_entity_index % 100),
        dword_0x10: i32::from(source_entity_index % 100),
        byte_0x38: 1,
        descriptor_index: MC2_ARCHER_ASSETS.descriptor,
        source_byte_39,
        xtype: 3,
        source_byte_3e,
        particle_index: MC2_ARCHER_ASSETS.visuals.idle,
        yaw: orientation,
        pitch: orientation,
        roll: orientation,
        fov: 0,
        shift_rot_x: ARCHER_SHIFT_ROT_X,
        shift_rot_y: ARCHER_SHIFT_ROT_Y,
        position,
        phase: 0,
        drawing_enabled: true,
        active: true,
    }
}

impl ArcherConstructorPayload {
    /// Project the packet into the existing class-5 root carrier.  The
    /// runtime sidecar still carries byte-0x38, xtype, and descriptor index;
    /// those are installed by `allocate_authored_archer` below.
    #[must_use]
    pub(crate) fn into_class5_source(self) -> ImportedCreature {
        ImportedCreature {
            source_entity_index: self.source_entity_index,
            entity_rng: self.entity_rng,
            authored_index: self.authored_index,
            model: self.model,
            action: self.action,
            minimum_speed: self.minimum_speed,
            maximum_speed: self.maximum_speed,
            actual_speed: self.actual_speed,
            max_life: self.max_life,
            life: self.life,
            mana: self.mana,
            max_mana: self.max_mana,
            subspell_index: self.subspell_index,
            dword_0x10: self.dword_0x10,
            pending_word_0x62: 0,
            word_0x26: 0,
            word_0x24: 0,
            byte_0x3b: 0,
            word_0x96_150: 0,
            byte_0x46_70: 0,
            particle_index: self.particle_index,
            source_byte_3e: self.source_byte_3e,
            source_byte_39: self.source_byte_39,
            yaw: self.yaw,
            pitch: self.pitch,
            roll: self.roll,
            fov: self.fov,
            shift_rot_x: self.shift_rot_x,
            shift_rot_y: self.shift_rot_y,
            position: self.position,
            phase: self.phase,
            drawing_enabled: self.drawing_enabled,
            active: self.active,
        }
    }
}

impl WorldObjectState {
    /// A House's ordinary defender/random-resident constructor is the same
    /// Archer family, including its constructor RNG and real action callbacks.
    /// `AddHouse0A_2D_38330` only adds a one-point mailbox for a defender;
    /// neither it nor `GetRandManaSphere_38270` copies the House's owner/id.
    pub(crate) fn allocate_house_archer(
        &mut self,
        parent_house: u16,
        _house_owner: u16,
        request: HouseResidentRequest,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        if request.model != ARCHER_MODEL {
            return None;
        }
        let before = self.clone();
        let slot = self.allocate_slot()?;
        let result = self.initialize_house_archer(slot, parent_house, request, Some(terrain));
        if result.is_none() {
            *self = before;
        }
        result
    }

    /// The House producer has already acquired this address from SourceArena.
    pub(crate) fn initialize_house_archer(
        &mut self,
        slot: u16,
        parent_house: u16,
        request: HouseResidentRequest,
        ground: Option<&SessionTerrain>,
    ) -> Option<u16> {
        if request.model != ARCHER_MODEL {
            return None;
        }
        let source = self.initialize_campaign_archer(
            slot,
            u16::MAX,
            request.position,
            ARCHER_MAX_LIFE,
            ground,
        )?;
        if let Some(state) = self
            .authored_class5_archer
            .iter_mut()
            .find(|row| row.source_entity_index == source.source_entity_index)
        {
            state.origin = ArcherOrigin::HouseSpawn(parent_house);
        }
        if request.attacker_entity_index != 0 {
            self.submit_authored_archer_damage(
                source.source_entity_index,
                request.attacker_entity_index,
                1,
            );
        }
        Some(source.source_entity_index)
    }

    fn commit_class9_model13_child(
        &mut self,
        request: ArcherChildRequest,
        castle_auxiliary_tail: bool,
    ) -> Option<ArcherChildPacket> {
        let state_before = self.clone();
        let source_entity_index = self.allocate_slot()?;
        let result = self.initialize_class9_model13_child(
            source_entity_index,
            request,
            castle_auxiliary_tail,
        );
        if result.is_none() {
            *self = state_before;
        }
        result
    }

    pub(crate) fn initialize_class9_model13_child(
        &mut self,
        source_entity_index: u16,
        request: ArcherChildRequest,
        castle_auxiliary_tail: bool,
    ) -> Option<ArcherChildPacket> {
        let entity_rng = self.new_event_rng(source_entity_index);
        let mut packet = archer_child_packet(
            source_entity_index,
            entity_rng,
            request,
            ARCHER_CHILD_PARTICLE_INDEX,
        );
        if castle_auxiliary_tail {
            // `sub_23E60` keeps AddEvent09_0D's NewEvent subspell (100),
            // then copies the model-15 auxiliary's xtype/xsubtype (3/-1).
            // The Archer-only sub_1CCE0 tail instead installs 250 and the
            // target's class/model, so it cannot be reused unchanged.
            packet.subspell_index = 100;
            packet.xtype = 3;
            packet.xsubtype = u8::MAX;
        }
        let position = Position {
            x: request.parent_position.x,
            y: request.parent_position.y,
            z: request
                .parent_position
                .z
                .wrapping_add(request.parent_fov / 2),
        };
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        // NewEvent_4A050 clears the source player/owner relation before the
        // class-9/model-13 constructor writes its own fields. Keep a reused
        // arena slot from leaking the prior occupant's owner into this child.
        self.source_owner.insert(source_entity_index, 0);
        // AddEvent09_0D + sub_1CCE0 retain the NewEvent-cleared word 0x34.
        // An arrow is an independent projectile, not an Archer body part:
        // linking it here makes sub_1FAA0 copy its lifetime into parent life.
        self.authored_class5_archer_children.push(
            packet.into_runtime(self.slot_generation(source_entity_index), castle_auxiliary_tail)
        );
        Some(packet)
    }

    /// Allocate one authored Archer through the real source free stack,
    /// NewEvent RNG, model-4 constructor counter, terrain/map projection, and
    /// reset-owned class-5 source arena.
    pub(crate) fn allocate_authored_archer(
        &mut self,
        authored_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if !is_authored_archer_row(authored_index) {
            return None;
        }
        self.allocate_campaign_archer(authored_index, position, ARCHER_MAX_LIFE, terrain)
    }

    /// Allocate a package-admitted class-5/model-4 row through the shared
    /// Archer constructor. The campaign adapter has already established the
    /// row's class/model identity, so source record numbers are data here,
    /// not an engine-level Level-2 allowlist.
    pub(crate) fn allocate_campaign_archer(
        &mut self,
        authored_index: u16,
        position: Position,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if !(1..=i32::MAX).contains(&max_life) {
            return None;
        }
        let state_before = self.clone();
        let source_entity_index = self.allocate_slot()?;
        let result = self.initialize_campaign_archer(
            source_entity_index,
            authored_index,
            position,
            max_life,
            Some(terrain),
        );
        if result.is_none() {
            *self = state_before;
        }
        result
    }

    fn initialize_campaign_archer(
        &mut self,
        source_entity_index: u16,
        authored_index: u16,
        position: Position,
        max_life: i32,
        ground: Option<&SessionTerrain>,
    ) -> Option<ImportedCreature> {
        if !(1..=i32::MAX).contains(&max_life) {
            return None;
        }
        let initial_rng = self.new_event_rng(source_entity_index);
        let source_byte_3e = self.class5_model4_constructor_phase;
        self.class5_model4_constructor_phase = source_byte_3e.wrapping_add(1);

        let mut position = position;
        if let Some(terrain) = ground {
            position.z = terrain.ground_height(position);
        }
        let payload = archer_constructor_payload(
            source_entity_index,
            initial_rng,
            authored_index,
            source_byte_3e,
            position,
            max_life,
        );
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            return None;
        }
        let source = payload.into_class5_source();
        self.source_rng
            .insert(source_entity_index, source.entity_rng);
        // NewEvent_4A050 memsets playerEntityIndex to zero. The Archer
        // constructor does not replace it, so a reused source slot must not
        // retain the previous occupant's owner relation.
        self.source_owner.insert(source_entity_index, 0);
        self.authored_class5.push(source);
        self.authored_class5_archer
            .push(ArcherRuntime {
                source_entity_index,
                entity_id: source_entity_index,
                origin: ArcherOrigin::AuthoredRecord(authored_index),
                slot_generation: self.slot_generation(source_entity_index),
                word_0x32: 0,
                word_0x34: 0,
                descriptor_index: payload.descriptor_index,
                byte_0x38: payload.byte_0x38,
                xtype: payload.xtype,
                pending_damage: 0,
                last_child_root_phase: 0,
                // NewEvent starts damageable (8); AddEventToMap adds 4.
                control_flags: 12,
                xsubtype: u8::MAX,
                stage: ArcherStageState::default(),
                proximity_delay: 0,
            });
        Some(source)
    }

    /// Submit one `sub_10C80(a2 = 0)` mailbox write to a live Archer root.
    pub(crate) fn submit_authored_archer_damage(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        if damage <= 0
            || attacker_slot == 0
            || attacker_slot == source_slot
            || !self.map_chains.is_linked(source_slot)
        {
            return false;
        }
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == ARCHER_MODEL
        }) else {
            return false;
        };
        let Some(runtime) = self
            .authored_class5_archer
            .iter_mut()
            .find(|runtime| runtime.source_entity_index == source_slot)
        else {
            return false;
        };
        DamageMailboxMut::new(&mut runtime.pending_damage, &mut source.pending_word_0x62).submit(
            damage,
            attacker_slot,
            DamageWriter::Ordinary,
        )
    }

    #[cfg(test)]
    pub(crate) fn stage_archer_mailbox_damage_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        self.submit_authored_archer_damage(source_slot, attacker_slot, damage)
    }
}

impl WorldObjectState {
    /// Allocate the child source slot and map relation without inventing a
    /// second child arena.  The caller must retain the returned packet in the
    /// shared reset/hash/reclaim carrier.  Failure before the map link leaves
    /// the free stack, source RNG map, and child state unchanged.
    pub(crate) fn allocate_archer_child_packet(
        &mut self,
        request: ArcherChildRequest,
    ) -> Option<ArcherChildPacket> {
        self.authored_class5_archer.iter().find(|state| {
            state.source_entity_index == request.parent_entity_index
                && self.authored_class5.iter().any(|source| {
                    source.active && source.source_entity_index == state.source_entity_index
                })
        })?;
        self.commit_class9_model13_child(request, false)
    }

    /// Commit the same `IfSubtypeCallCreatingManaSphere(..., 9, 13)` product
    /// with the Castle-specific constructor tail. Castle auxiliary action
    /// 122 sets only id, aim, target, xtype/xsubtype and the raised Z position.
    pub(crate) fn allocate_castle_auxiliary_projectile_packet(
        &mut self,
        request: ArcherChildRequest,
    ) -> Option<ArcherChildPacket> {
        self.commit_class9_model13_child(request, true)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ArcherStepResult {
    pub(crate) effects: ArcherActionEffects,
    pub(crate) target: Option<ArcherTarget>,
    pub(crate) map_synced: bool,
    death: Option<ArcherDeathRequest>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ArcherDeathRequest {
    position: Position,
    yaw: i16,
    mana: i32,
    owner: u16,
}

impl WorldObjectState {
    /// Dispatch one retained model-4 root from the ordinary dynamic cursor.
    /// The outer reset session supplies imported entity views; all action
    /// state, child allocation, source cadence, map projection, and rollback
    /// remain in this shared economy carrier.
    #[cfg(test)]
    pub(crate) fn step_authored_archer_slot(
        &mut self,
        source_slot: u16,
        context: ArcherActionContext<'_>,
        terrain: &SessionTerrain,
    ) -> Option<ArcherStepResult> {
        self.step_archer_action_packet(source_slot, context, terrain, false)
    }

    fn prepare_archer_source_slot(
        &mut self,
        source_slot: u16,
        context: ArcherActionContext<'_>,
        terrain: &SessionTerrain,
    ) -> Option<ArcherStepResult> {
        self.step_archer_action_packet(source_slot, context, terrain, true)
    }

    fn step_archer_action_packet(
        &mut self,
        source_slot: u16,
        mut context: ArcherActionContext<'_>,
        terrain: &SessionTerrain,
        arena_allocation: bool,
    ) -> Option<ArcherStepResult> {
        let source_index = self.authored_class5.iter().position(|source| {
            // The numeric callback scan tests the current class/action,
            // without rechecking the hide bit. An earlier Skeleton may hide
            // this root before its visit; it still executes once now and is
            // reclaimed by the following pass's prologue.
            source.active && source.source_entity_index == source_slot
        })?;
        let archer_index = self
            .authored_class5_archer
            .iter()
            .position(|state| state.source_entity_index == source_slot)?;
        let state_before = self.clone();
        let mut source = self.authored_class5[source_index];
        let mut archer_state = self.authored_class5_archer[archer_index];
        let mut word_0x32 = archer_state.word_0x32;
        let mut death = None;
        context.linked_head = archer_state.word_0x34;
        context.control_flags = archer_state.control_flags;
        context.stage = archer_state.stage;

        let mut effects = match source.action {
            ARCHER_ACTION_STATIONARY => {
                step_archer_action32(&mut source, &mut word_0x32, &mut context)
            }
            ARCHER_ACTION => step_archer_action33(&mut source, &mut word_0x32, &mut context),
            ARCHER_ACTION_ATTACK => step_archer_action34(&mut source, &mut context),
            ARCHER_ACTION_LINK => step_archer_action35(&mut source, &mut word_0x32, &mut context),
            ARCHER_ACTION_HIT => {
                step_archer_action36(&mut source);
                if source.action == ARCHER_ACTION_KILL {
                    self.prekill_archer_chain(&mut source, archer_state.word_0x34);
                    if let Some(killer) = context
                        .relations
                        .iter()
                        .find(|row| row.slot == source.word_0x24)
                        .map(|row| row.target)
                        .or_else(|| {
                            context
                                .entities
                                .iter()
                                .copied()
                                .find(|target| target.entity_index == source.word_0x24)
                        })
                        && awards_creature_kill(
                            source.model,
                            archer_state.entity_id,
                            context
                                .relations
                                .iter()
                                .find(|row| row.slot == killer.entity_index)
                                .map_or(killer.entity_index, |row| row.source_id),
                            killer.class,
                            killer.model,
                        )
                    {
                        self.record_authored_creature_kill(killer.entity_index);
                    }
                }
                ArcherActionEffects::default()
            }
            ARCHER_ACTION_KILL => {
                // `KillArcher_201040` calls KillEntity only on the phase-zero
                // cadence. Visits at phases 1..7 retain the row and consume no
                // allocation. The common UpdateEntities epilogue below then
                // advances byte 0x3E exactly once.
                if source.source_byte_3e & 7 == 0 {
                    let owner_entity_index = self.source_owner(source.source_entity_index);
                    if source.mana > 0 {
                        // KillEntity_1C930 advances the dying row's RNG once
                        // before TransformEntityToManaSphere_36BA0 consumes
                        // the resulting stream value.
                        source.entity_rng = next_rng16(source.entity_rng);
                    }
                    if arena_allocation {
                        death = Some(ArcherDeathRequest {
                            position: source.position,
                            yaw: source.yaw,
                            mana: source.mana,
                            owner: owner_entity_index,
                        });
                    } else {
                        let _ = self.spawn_mana_sphere_from_death(
                            source.source_entity_index,
                            source.position,
                            source.yaw,
                            source.entity_rng,
                            source.mana,
                            owner_entity_index,
                            terrain,
                        );
                        if context.control_flags & 0x10_0000 == 0 {
                            let _ = self.spawn_death_burst_from_death_with_id(
                                source.source_entity_index,
                                archer_state.entity_id,
                                source.position,
                            );
                        }
                    }
                    source.drawing_enabled = false;
                }
                ArcherActionEffects::default()
            }
            ARCHER_ACTION_IDLE_VISUAL => step_archer_action39(&mut source, &mut context),
            // str50[38] has no source callback. Never manufacture a visual
            // update or advance its callback clock for this unsupported slot.
            _ => return None,
        };

        if !arena_allocation && let Some(request) = effects.child_request {
            if self.allocate_archer_child_packet(request).is_none() {
                effects.target_feedback_entity = None;
            }
            archer_state.word_0x34 = self.authored_class5_archer[archer_index].word_0x34;
        }
        if effects.population_decrement {
            self.decrement_source_creature_population();
        }
        if let Some(peer) = effects.peer_update {
            if let Some(root) = self
                .authored_class5
                .iter_mut()
                .find(|root| root.active && root.source_entity_index == peer.entity_index)
            {
                root.action = peer.action;
                root.word_0x96_150 = peer.word_0x96_150;
            }
            if let Some(state) = self
                .authored_class5_archer
                .iter_mut()
                .find(|state| state.source_entity_index == peer.entity_index)
            {
                state.word_0x32 = peer.word_0x32;
            }
        }
        if let Some(visual) = effects.visual {
            archer_state.xtype = visual.xtype;
            archer_state.xsubtype = visual.xsubtype;
        }
        if archer_state.stage.mode == 14 {
            let mut current = archer_state.word_0x34;
            for _ in 0..=self.authored_class5_archer_children.len() {
                let Some(child) = self
                    .authored_class5_archer_children
                    .iter_mut()
                    .find(|child| child.source_entity_index == current)
                else {
                    break;
                };
                child.control_flags =
                    (child.control_flags & !0x0600_0000) | (context.control_flags & 0x0600_0000);
                current = child.word_0x34;
                if current == 0 {
                    break;
                }
            }
        }
        archer_state.control_flags = context.control_flags;
        archer_state.stage = context.stage;
        if !arena_allocation {
            source.source_byte_3e = source.source_byte_3e.wrapping_add(1);
            source.phase = source.phase.wrapping_add(1);
        }
        archer_state.word_0x32 = word_0x32;
        archer_state.pending_damage = context.pending_damage;
        self.authored_class5[source_index] = source;
        self.authored_class5_archer[archer_index] = archer_state;
        self.source_rng.insert(source_slot, source.entity_rng);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_err()
        {
            *self = state_before;
            return None;
        }
        Some(ArcherStepResult {
            effects,
            target: context.target,
            map_synced: true,
            death,
        })
    }

    fn prekill_archer_chain(&mut self, source: &mut ImportedCreature, chain_head: u16) {
        let mut current = chain_head;
        let mut visits = 0_usize;
        while current != 0 && visits <= self.authored_class5_archer_children.len() {
            let Some(child_index) = self
                .authored_class5_archer_children
                .iter()
                .position(|child| child.active && child.source_entity_index == current)
            else {
                break;
            };
            let child = &mut self.authored_class5_archer_children[child_index];
            child.action = ARCHER_ACTION_KILL;
            inherit_killer(&mut source.word_0x24, child.word_0x24);
            current = child.word_0x34;
            visits = visits.wrapping_add(1);
        }
    }

    /// Class/model, protection flags and mana at the current source visit.
    /// Resolve typed live carriers before the imported reset rows.
    pub(crate) fn archer_arrow_target_properties(
        &self,
        slot: u16,
        imported: &[EntitySnapshot],
    ) -> Option<(u8, u8, u32, i32)> {
        if let Some(actor) = self
            .castle_defenders
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            return Some((5, 15, actor.control_flags, actor.mana));
        }
        if let Some(part) = self
            .authored_dragon_parts
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            return Some((5, part.model, 8, part.mana));
        }
        if let Some(root) = self
            .authored_class5
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            let flags = self
                .authored_class5_archer
                .iter()
                .find(|row| row.source_entity_index == slot)
                .map(|row| row.control_flags)
                .or_else(|| {
                    self.authored_dragons
                        .iter()
                        .find(|row| row.source_entity_index == slot)
                        .map(|row| row.control_flags)
                })
                .unwrap_or(8);
            return Some((5, root.model, flags, root.mana));
        }
        if let Some(bee) = self
            .bee_creatures
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            return Some((bee.source_class, bee.model, bee.control_flags, bee.mana));
        }
        if let Some(castle) = self.castle_at(slot) {
            return Some((3, 2, castle.control_flags, castle.mana));
        }
        imported
            .get(usize::from(slot))
            .filter(|row| row.active)
            .map(|row| (row.class, row.model, row.control_flags, row.mana))
    }

    /// AddArcherArrow_672E0 on the shared source cursor. A hidden arrow is
    /// reclaimed only at the following source boundary. The third return
    /// value requests the reflector's source family-8 experience award.
    pub(in crate::native_world) fn step_authored_class5_archer_child_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        imported_entities: &[EntitySnapshot],
    ) -> (
        bool,
        Option<economy::damage::Class10Model0Step>,
        Option<u16>,
    ) {
        let targets = self.arrow_collision_targets(imported_entities).into_iter().filter_map(|target| {
            let (_, _, control_flags, mana) = self.archer_arrow_target_properties(target.source_slot, imported_entities)?;
            Some(crate::native_world::creatures::archer::ArrowCollisionTarget {
                half_depth: target.half_width, target, control_flags, mana,
            })
        }).collect();
        let owner_class_model = self.authored_class5_archer_children.iter()
            .find(|child| child.active && child.source_entity_index == source_slot)
            .and_then(|child| self.archer_arrow_target_properties(child.entity_id, imported_entities))
            .map(|(class, model, _, _)| (class, model));
        let frame = crate::native_world::creatures::archer::ArrowCollisionFrame { targets, owner_class_model };
        self.step_authored_class5_archer_child_with_frame(source_slot, terrain, &frame)
    }

    pub(crate) fn step_authored_class5_archer_child_with_frame(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        frame: &crate::native_world::creatures::archer::ArrowCollisionFrame,
    ) -> (
        bool,
        Option<economy::damage::Class10Model0Step>,
        Option<u16>,
    ) {
        let Some(child_index) = self
            .authored_class5_archer_children
            .iter()
            .position(|child| child.active && child.source_entity_index == source_slot)
        else {
            return (false, None, None);
        };
        let state_before = self.clone();
        let mut child = self.authored_class5_archer_children[child_index];
        let launch_rng = if child.action == ARCHER_CHILD_ACTION && child.control_flags & 2 == 0 {
            self.advance_global_rng();
            Some(self.global_rng)
        } else {
            None
        };
        let ordered = ordered_arrow_candidates(&self.map_chains, &child, &frame.targets);
        let effects = step_archer_arrow(
            &mut child,
            terrain,
            &ordered,
            frame.owner_class_model,
            launch_rng,
        );
        if let Some(sound) = effects.launch_sound {
            mark_source_audio_call(SourceAudioCallTag::ArcherArrowLaunch);
            self.prepare_sound(source_slot, source_slot, -1, sound);
        }
        if let Some(target) = effects.reflection {
            self.prepare_sound(source_slot, target, -1, 28);
        }
        let damage = effects
            .impact
            .map(|impact| economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index: impact.owner,
                payload: impact.damage,
                position: impact.position,
            });
        let reflection = effects.reflection;
        self.authored_class5_archer_children[child_index] = child;
        self.source_rng.insert(source_slot, child.entity_rng);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: child.position.x,
                y: child.position.y,
            })
            .is_err()
        {
            *self = state_before;
            return (false, None, None);
        }
        (true, damage, reflection)
    }
}

#[cfg(test)]
mod tests;
