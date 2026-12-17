//! Source Dragon construction without owning a session or allocator.
use super::{
    DRAGON_ACTUAL_SPEED, DRAGON_CONSTRUCTOR_FLAGS, DRAGON_DESCRIPTOR_CADENCE, DRAGON_INITIAL_MANA,
    DRAGON_MODEL, DRAGON_PART_ACTION, DRAGON_RENDER_ROTATION, DRAGON_RENDER_SPEED,
    DRAGON_ROAM_ACTION, DRAGON_SEGMENT_MANA, DRAGON_SUBSPELL_INDEX, DragonPredecessor,
};
use crate::goat::GoatPlayerTarget;
use crate::level_definition::DRAGON_CLASS_PROPERTIES;
use crate::native_world::{
    AuthoredDragonPart, AuthoredDragonRuntime, ImportedCreatureRuntime,
    ImportedCreature, next_rng16,
};
use crate::renderable_map_chain::RenderableMapChains;
use crate::{FlightWorld, Position};

#[derive(Clone, Copy)]
pub(crate) struct DragonConstructionBindings {
    pub descriptor: u16,
    pub root_particle: u16,
    pub first_part_particle: u16,
}

/// `sub_4B240` root immediately after NewEvent. Allocation and map linkage
/// remain with the caller; `rng` is the source-global value at this birth.
pub(crate) fn root(
    slot: u16,
    authored_index: u16,
    position: Position,
    max_life: i32,
    rng: u32,
    phase: u8,
    bindings: DragonConstructionBindings,
) -> (
    ImportedCreature,
    ImportedCreatureRuntime,
    AuthoredDragonRuntime,
) {
    let entity_rng = next_rng16(slot.wrapping_add(rng as u16));
    let heading = i16::try_from(entity_rng & 0x07ff)
        .expect("Dragon heading fits i16")
        .wrapping_sub(1);
    let source = ImportedCreature {
        source_entity_index: slot,
        entity_rng,
        authored_index,
        model: DRAGON_MODEL,
        action: DRAGON_ROAM_ACTION,
        minimum_speed: DRAGON_CLASS_PROPERTIES.minimum_speed,
        maximum_speed: DRAGON_CLASS_PROPERTIES.maximum_speed,
        actual_speed: DRAGON_ACTUAL_SPEED,
        max_life,
        life: max_life,
        mana: DRAGON_INITIAL_MANA,
        max_mana: DRAGON_CLASS_PROPERTIES.max_mana,
        subspell_index: DRAGON_SUBSPELL_INDEX,
        dword_0x10: i32::from(slot % 100),
        pending_word_0x62: 0,
        word_0x26: 0,
        word_0x24: 0,
        byte_0x3b: 0,
        word_0x96_150: 0,
        byte_0x46_70: 0,
        particle_index: bindings.root_particle,
        source_byte_3e: phase,
        source_byte_39: DRAGON_DESCRIPTOR_CADENCE
            .wrapping_sub(phase % DRAGON_DESCRIPTOR_CADENCE)
            .wrapping_add(4),
        yaw: heading,
        pitch: heading,
        roll: heading,
        fov: 0,
        shift_rot_x: DRAGON_RENDER_SPEED / 2,
        shift_rot_y: DRAGON_RENDER_ROTATION / 2,
        position,
        phase: 0,
        drawing_enabled: true,
        active: true,
    };
    let runtime = ImportedCreatureRuntime {
        source_entity_index: slot,
        byte_0x38: 1,
        xtype: 3,
        descriptor_index: bindings.descriptor,
        pending_damage: 0,
        linked_head: 0,
    };
    let dragon = AuthoredDragonRuntime {
        source_entity_index: slot,
        entity_id: slot,
        stage_var1: 0,
        stage_var2: 0,
        stage_relation: 0,
        parent_entity_index: 0,
        parent_generation: 0,
        stage_remaining: 0,
        alliance_duration: 0,
        linked_entity_index: 0,
        word_0x36: 96,
        control_flags: DRAGON_CONSTRUCTOR_FLAGS,
        font_type_index: 0,
        dodge_remaining: 0,
        render_yaw: DRAGON_RENDER_ROTATION / 2,
        render_pitch: DRAGON_RENDER_SPEED / 2,
        render_roll: DRAGON_RENDER_SPEED / 2,
        render_fov: DRAGON_RENDER_ROTATION / 2,
        movement_blocked: false,
    };
    (source, runtime, dragon)
}

/// One raw root copy from the real constructor; mutates root mana exactly
/// after each successful part allocation, preserving the first-part payload.
pub(crate) fn part(
    source: &mut ImportedCreature,
    part_slot: u16,
    part_index: usize,
    previous_slot: u16,
    bindings: DragonConstructionBindings,
) -> AuthoredDragonPart {
    let speed = DRAGON_CLASS_PROPERTIES.part_spacing[part_index];
    let rotation = DRAGON_CLASS_PROPERTIES.part_height[part_index];
    let row = AuthoredDragonPart {
        source_entity_index: part_slot,
        root_authored_index: source.authored_index,
        entity_id: source.source_entity_index,
        entity_rng: source.entity_rng,
        control_flags: DRAGON_CONSTRUCTOR_FLAGS,
        parent_entity_index: 0,
        previous_entity_index: previous_slot,
        next_entity_index: 0,
        word_0x36: speed / 2,
        pending_word_0x62: 0,
        pending_damage: 0,
        word_0x24: source.word_0x24,
        word_0x26: 0,
        model: DRAGON_MODEL,
        action: DRAGON_PART_ACTION,
        source_byte_3e: u8::try_from(part_index).expect("Dragon part index fits u8"),
        source_byte_39: source.source_byte_39,
        max_life: source.max_life,
        life: source.life,
        mana: source.mana,
        subspell_index: source.subspell_index,
        particle_index: u16::try_from(part_index)
            .expect("Dragon part index fits u16")
            .wrapping_add(bindings.first_part_particle),
        yaw: source.yaw,
        pitch: source.pitch,
        roll: source.roll,
        fov: source.fov,
        render_yaw: rotation / 2,
        render_pitch: speed / 2,
        render_roll: speed / 2,
        render_fov: rotation / 2,
        position: source.position,
        drawing_enabled: true,
        active: true,
    };
    source.mana = DRAGON_SEGMENT_MANA;
    row
}

/// Source action232: follow the current predecessor, then consume this
/// segment's independent mailbox. Caller owns source phase and map linkage.
pub(crate) fn visit_part<W: FlightWorld>(
    part: &mut AuthoredDragonPart,
    predecessor: DragonPredecessor,
    world: &W,
) -> bool {
    if part.action == super::DRAGON_KILL_ACTION {
        return true;
    }
    if part.action != DRAGON_PART_ACTION {
        return false;
    }
    if part.source_byte_39 == 0 && part.source_byte_3e & 3 == 0 && predecessor.yaw.is_none() {
        return false;
    }
    if predecessor.class != 5 {
        part.drawing_enabled = false;
        part.control_flags |= crate::native_world::ENTITY_DRAW_DISABLED_BIT;
    }
    if part.source_byte_39 != 0 {
        let (yaw, pitch) =
            crate::combat::projectile::projectile_guidance_angles(part.position, predecessor.position);
        part.yaw = yaw;
        part.pitch = pitch;
        let mut position = predecessor.position;
        crate::move_entity(&mut position, yaw, pitch, part.word_0x36.wrapping_neg());
        world.set_source_predicted_position(position);
        part.position = position;
        if part.pending_word_0x62 != 0 {
            part.life = part.life.wrapping_sub(part.pending_damage);
            part.word_0x26 = part.pending_word_0x62;
            part.pending_word_0x62 = 0;
            part.pending_damage = 0;
        } else {
            part.word_0x26 = 0;
        }
    } else if part.source_byte_3e & 3 == 0 {
        part.position = predecessor.position;
        if let Some(yaw) = predecessor.yaw {
            part.yaw = yaw;
        }
    }
    true
}

/// The source action-1 visit. `roots` and `dragons` describe the frozen
/// membership with current values at each reached source slot; a single-root
/// world can pass its current root and state. The returned flag is the source
/// population decrement when terrain kills this actor.
pub(crate) fn roam<W: FlightWorld>(
    source: &mut ImportedCreature,
    runtime: &mut ImportedCreatureRuntime,
    state: &mut AuthoredDragonRuntime,
    parts: &[AuthoredDragonPart],
    players: &[GoatPlayerTarget],
    peer_slots: &[u16],
    roots: &[ImportedCreature],
    dragons: &[AuthoredDragonRuntime],
    world: &W,
    map: &RenderableMapChains,
    threats: &[super::DragonProjectileThreat],
) -> bool {
    let mut killed = false;
    if !super::consume_dragon_damage(source, runtime, parts, world) {
        killed = super::step_dragon_motion(source, state, world);
        if source.source_byte_3e % DRAGON_DESCRIPTOR_CADENCE == 0 {
            super::apply_dragon_wander(source);
            if source.source_byte_39 != 0 {
                if let Some(target) = super::nearest_dragon_player(*source, players) {
                    source.word_0x96_150 = target;
                    source.action = super::DRAGON_ATTACK_ACTION;
                } else if let Some(peer) =
                    super::nearest_unlinked_dragon(*source, peer_slots, roots, dragons)
                {
                    state.linked_entity_index = peer;
                    source.action = super::DRAGON_LINK_ACTION;
                }
            }
        }
    }
    super::step_dragon_tails(source, state, world, map, threats);
    killed
}

/// Source action2 through the launch decision. The caller allocates the
/// projectile and applies target feedback before invoking `attack_tail`.
pub(crate) fn attack<W: FlightWorld>(
    source: &mut ImportedCreature,
    runtime: &mut ImportedCreatureRuntime,
    state: &mut AuthoredDragonRuntime,
    parts: &[AuthoredDragonPart],
    target: Option<GoatPlayerTarget>,
    peer_slots: &[u16],
    roots: &[ImportedCreature],
    dragons: &[AuthoredDragonRuntime],
    world: &W,
    prelude_done: bool,
) -> (bool, Option<super::DragonFireballLaunch>, bool) {
    let mut killed = false;
    let mut fireball = None;
    let mut tail_due = false;
    if prelude_done || !super::consume_dragon_damage(source, runtime, parts, world) {
        tail_due = true;
        if !prelude_done {
            killed = super::step_dragon_motion(source, state, world);
        }
        let target = target.filter(|target| {
            target.entity_index == source.word_0x96_150
                && target.control_flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT == 0
        });
        if let Some(target) = target {
            if source.source_byte_3e & 3 == 0 {
                source.roll = i16::try_from(crate::heading_for_positions(
                    source.position,
                    target.position,
                ))
                .expect("Dragon target heading fits i16");
                if let Some(peer) = super::first_close_dragon(
                    *source,
                    peer_slots,
                    roots,
                    dragons,
                    DRAGON_RENDER_SPEED / 2,
                    false,
                ) {
                    source.roll =
                        i16::try_from(crate::heading_for_positions(peer.position, source.position))
                            .expect("Dragon separation heading fits i16");
                }
            }
            if source.source_byte_3e % DRAGON_DESCRIPTOR_CADENCE == 0 {
                if super::distance_3d_wrapped(source.position, target.position)
                    >= u32::from(super::DRAGON_RANGE)
                {
                    source.action = DRAGON_ROAM_ACTION;
                } else {
                    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(
                        source.position,
                        target.position,
                    );
                    let mut position = source.position;
                    position.z = position.z.wrapping_add(DRAGON_RENDER_ROTATION / 2);
                    fireball = Some(super::DragonFireballLaunch {
                        owner_entity_index: source.source_entity_index,
                        target_entity_index: target.entity_index,
                        constructor_position: source.position,
                        position,
                        target_position: target.position,
                        yaw,
                        pitch,
                        payload: super::DRAGON_FIREBALL_PAYLOAD,
                    });
                }
            }
        } else {
            source.action = DRAGON_ROAM_ACTION;
        }
    }
    (killed, fireball, tail_due)
}

pub(crate) fn attack_tail<W: FlightWorld>(
    source: &mut ImportedCreature,
    state: &mut AuthoredDragonRuntime,
    world: &W,
    map: &RenderableMapChains,
    threats: &[super::DragonProjectileThreat],
) {
    super::step_dragon_tails(source, state, world, map, threats);
}

/// Source action3, including its current linked peer and retaliatory write.
/// The returned peer write must be applied to that current source address.
pub(crate) fn linked<W: FlightWorld>(
    source: &mut ImportedCreature,
    runtime: &mut ImportedCreatureRuntime,
    state: &mut AuthoredDragonRuntime,
    parts: &[AuthoredDragonPart],
    peer_slots: &[u16],
    roots: &[ImportedCreature],
    dragons: &[AuthoredDragonRuntime],
    world: &W,
    map: &RenderableMapChains,
    threats: &[super::DragonProjectileThreat],
) -> (bool, Option<(u16, u16)>) {
    let peer = roots.iter().copied().find(|peer| {
        peer.source_entity_index == state.linked_entity_index
            && peer.source_entity_index != source.source_entity_index
            && peer.active
            && peer.drawing_enabled
            && peer.life >= 0
            && peer.model == DRAGON_MODEL
    });
    let mut killed = false;
    let mut retaliation = None;
    if super::consume_dragon_damage(source, runtime, parts, world) {
        retaliation = peer.map(|peer| (peer.source_entity_index, source.word_0x26));
        state.linked_entity_index = 0;
    } else {
        killed = super::step_dragon_motion(source, state, world);
        if let Some(peer) = peer {
            if source.source_byte_3e % DRAGON_DESCRIPTOR_CADENCE == 0 {
                match peer.action {
                    0 | DRAGON_ROAM_ACTION => {}
                    super::DRAGON_ATTACK_ACTION => {
                        source.word_0x96_150 = peer.word_0x96_150;
                        state.linked_entity_index = 0;
                        source.action = super::DRAGON_ATTACK_ACTION;
                    }
                    super::DRAGON_LINK_ACTION => {
                        state.linked_entity_index = dragons
                            .iter()
                            .find(|candidate| {
                                candidate.source_entity_index == peer.source_entity_index
                            })
                            .map_or(0, |candidate| candidate.linked_entity_index);
                    }
                    _ => {
                        state.linked_entity_index = 0;
                        source.action = DRAGON_ROAM_ACTION;
                    }
                }
                if source.action == super::DRAGON_LINK_ACTION {
                    if let Some(heading_target) = roots.iter().find(|candidate| {
                        candidate.active
                            && candidate.source_entity_index == state.linked_entity_index
                    }) {
                        source.roll = i16::try_from(crate::heading_for_positions(
                            source.position,
                            heading_target.position,
                        ))
                        .expect("Dragon peer heading fits i16");
                        if let Some(close_peer) = super::first_close_dragon(
                            *source, peer_slots, roots, dragons, 256, true,
                        ) {
                            source.roll = i16::try_from(crate::heading_for_positions(
                                close_peer.position,
                                source.position,
                            ))
                            .expect("Dragon separation heading fits i16");
                        }
                        source.actual_speed = peer.maximum_speed.wrapping_add(peer.actual_speed);
                    }
                }
            }
        } else {
            state.linked_entity_index = 0;
            source.action = DRAGON_ROAM_ACTION;
        }
    }
    super::step_dragon_tails(source, state, world, map, threats);
    (killed, retaliation)
}

/// Source action4 copies each linked segment's kill action and first killer
/// before the root enters action5. Action5 is due on its own phase cadence.
pub(crate) fn lifecycle(
    source: &mut ImportedCreature,
    runtime: &ImportedCreatureRuntime,
    parts: &mut [AuthoredDragonPart],
) -> super::DragonLifecycleStep {
    if source.action == super::DRAGON_PRE_KILL_ACTION {
        let mut part_slot = runtime.linked_head;
        while part_slot != 0 {
            let Some(part) = parts
                .iter_mut()
                .find(|part| part.source_entity_index == part_slot)
            else {
                break;
            };
            part.action = super::DRAGON_KILL_ACTION;
            crate::combat::actors::inherit_killer(&mut source.word_0x24, part.word_0x24);
            part_slot = part.next_entity_index;
        }
        let pre_kill_credit = (source.word_0x24 != 0).then_some(source.word_0x24);
        source.action = super::DRAGON_KILL_ACTION;
        return super::DragonLifecycleStep {
            handled: true,
            retained_for_epilogue: true,
            pre_kill_credit,
            death_due: false,
        };
    }
    if source.action != super::DRAGON_KILL_ACTION {
        return super::DragonLifecycleStep::default();
    }
    super::DragonLifecycleStep {
        handled: true,
        retained_for_epilogue: true,
        pre_kill_credit: None,
        death_due: source.source_byte_3e & 7 == 0,
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DragonDeath {
    pub position: Position,
    pub yaw: i16,
    pub mana: i32,
}

/// Prepare `KillEntity_1C930` before NewEvent: its RNG advance precedes the
/// sphere constructor. The caller must resolve the current slot after each
/// allocation and hide that current occupant, just as the MC2 arena does.
pub(crate) fn prepare_death(position: Position, yaw: i16, mana: i32, rng: &mut u16) -> DragonDeath {
    if mana > 0 {
        *rng = next_rng16(*rng);
    }
    DragonDeath {
        position,
        yaw,
        mana,
    }
}
