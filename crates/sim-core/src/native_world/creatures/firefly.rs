//! Authored class-5/model-19 Firefly construction, patrol, roaming, and charge.
//!
//! The ordinary actions 159, 153, 154, and 155 plus the 156/157 death tail are
//! implemented here. Fireball emission, death conversion, and reclaim use the
//! shared dynamic arena rather than a Level-1-only creature path.

pub(crate) mod portable;
pub(crate) mod linked;

use super::super::{
    ENTITY_DRAW_DISABLED_BIT, EntitySnapshot,
    ImportedCreatureRuntime, ImportedCreature, ArenaObjectKind,
    EconomyEvent, WorldObjectState, RenderableMapSeed, RuntimeRelation, next_rng16,
};
use crate::campaign::source_arena::{CreatureRootOrigin, SourceArena, SourceEntityHandle};
use crate::goat::GoatPlayerTarget;
use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
use crate::native_world::{ParticleParameter, RuntimeSnapshot, SessionTerrain};
use crate::{FlightWorld, Position};

pub(crate) const FIREFLY_MODEL: u8 = 19;
pub(crate) const FIREFLY_IDLE_ACTION: u8 = 152;
pub(crate) const FIREFLY_ROAM_ACTION: u8 = 153;
pub(crate) const FIREFLY_ATTACK_ACTION: u8 = 154;
pub(crate) const FIREFLY_LINKED_ACTION: u8 = 155;
pub(crate) const FIREFLY_PRE_KILL_ACTION: u8 = 156;
pub(crate) const FIREFLY_KILL_ACTION: u8 = 157;
pub(crate) const FIREFLY_STAGE_ACTION: u8 = 159;
/// MC2 source selectors and sprite dimensions supplied to Firefly consumers.
pub(crate) struct Mc2FireflyAssets {
    pub(crate) descriptor: u16,
    pub(crate) particle: u16,
    pub(crate) shift_x: i16,
    pub(crate) shift_y: i16,
    pub(crate) charge_sound_base: u16,
}

pub(crate) const MC2_FIREFLY_ASSETS: Mc2FireflyAssets = Mc2FireflyAssets {
    descriptor: 88,
    particle: 287,
    shift_x: 85,
    shift_y: 51,
    charge_sound_base: 43,
};

/// Allocate one ordinary `sub_4C6B0` Firefly before the producer applies its
/// own stage, ownership and lifetime fields.
pub(crate) fn allocate_source_default(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    position: Position,
) -> std::result::Result<Option<SourceEntityHandle>, String> {
    particles
        .get(usize::from(MC2_FIREFLY_ASSETS.particle))
        .and_then(ParticleParameter::animation_limit)
        .ok_or_else(|| "Firefly constructor requires retained particle287".to_owned())?;

    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    arena
        .objects
        .initialize_authored_firefly_at_slot(
            slot,
            None,
            position,
            None,
            FIREFLY_CLASS_PROPERTIES.max_life,
            terrain,
        )
        .ok_or_else(|| format!("Firefly constructor failed at slot{slot}"))?;

    let source_position = arena.objects.authored_class5.iter()
        .find(|source| source.active && source.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly constructor lost typed source at slot{slot}"))?
        .position;
    crate::world::effects::sync_position(arena, terrain, slot, source_position, true, false)?;
    let handle = arena.handle(slot)
        .ok_or_else(|| format!("Firefly constructor lost allocated slot{slot}"))?;
    Ok(Some(handle))
}

/// Source `sub_3A5B0` applies the Army-specific fields after ordinary
/// construction. Boss births use the same constructor with their own fields.
pub(crate) fn allocate_summoned(
    arena: &mut SourceArena,
    _runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    position: Position,
    parent_slot: u16,
    owner_id: u16,
    holder_slot: u16,
) -> std::result::Result<Option<SourceEntityHandle>, String> {
    let Some(handle) = allocate_source_default(arena, terrain, particles, position)? else {
        return Ok(None);
    };
    let slot = handle.source_slot;

    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|source| source.active && source.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly Army summon lost typed source at slot{slot}"))?;
    source.action = FIREFLY_STAGE_ACTION;
    source.mana = 0;
    source.max_mana = 0;
    source.word_0x96_150 = 0;

    let parent_generation = arena.slot_generation(parent_slot);
    let runtime_state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly Army summon lost runtime state at slot{slot}"))?;
    runtime_state.stage_var1 = 0;
    runtime_state.stage_var2 = 13;
    runtime_state.stage_target = Position::default();
    runtime_state.parent_entity_index = parent_slot;
    runtime_state.parent_generation = parent_generation;
    runtime_state.word_0x2e = 250;
    runtime_state.entity_id = owner_id;

    if !arena.bind_dynamic_creature_origin(
        handle,
        crate::level_definition::CreatureKind::Firefly,
        CreatureRootOrigin::SummonedSpell { holder_slot },
    ) {
        return Err(format!(
            "Firefly Army summon at slot{slot} lost generation-bound origin"
        ));
    }
    Ok(Some(handle))
}

/// Preserve the caster generation carried by an Army ring, even if the
/// numeric parent slot was reused before this Firefly was constructed.
pub(crate) fn inherit_summoned_parent_generation(
    arena: &mut SourceArena,
    child: SourceEntityHandle,
    parent: SourceEntityHandle,
) -> std::result::Result<(), String> {
    if arena.resolve(child).is_none() {
        return Err("Summoned Firefly lost its source generation".to_owned());
    }
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| {
            state.source_entity_index == child.source_slot
                && state.stage_var2 == 13
                && state.parent_entity_index == parent.source_slot
        })
        .ok_or("Summoned Firefly lost its parent sidecar")?;
    state.parent_generation = parent.generation;
    Ok(())
}

/// Project the current typed occupant into the source fields read by the
/// Alliance impact rule. This temporary value is never installed in the
/// arena: the Firefly sidecars remain the authority for the live actor.
pub(crate) fn alliance_projection(arena: &SourceArena, slot: u16) -> Option<EntitySnapshot> {
    let handle = arena.handle(slot)?;
    if !matches!(arena.resolve(handle), Some(crate::campaign::source_arena::SourceEntityView::Dynamic(
        ArenaObjectKind::AuthoredClass5
    ))) {
        return None;
    }
    let source = arena.objects.authored_class5.iter().find(|row| {
        row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL
    })?;
    let state = arena.objects.authored_fireflies.iter().find(|row| row.source_entity_index == slot)?;
    let mut row = arena.entities.get(usize::from(slot))?.clone();
    row.active = true;
    row.record[2] = 1;
    row.source_id = state.entity_id;
    row.record[30..32].copy_from_slice(&state.entity_id.to_le_bytes());
    row.class = 5;
    row.model = FIREFLY_MODEL;
    row.record[67] = 5;
    row.record[68] = FIREFLY_MODEL;
    row.set_source_action(source.action);
    row.set_position(source.position);
    row.set_life(source.life);
    row.set_control_flags((state.control_flags & !0x400) | if source.drawing_enabled { 0 } else { 0x400 });
    row.record[44..46].copy_from_slice(&state.parent_entity_index.to_le_bytes());
    row.record[50..52].copy_from_slice(&state.word_0x2e.to_le_bytes());
    row.record[52..54].copy_from_slice(&state.alliance_duration.to_le_bytes());
    row.record[76] = state.stage_var1;
    row.record[77] = state.stage_var2;
    row.record[78..80].copy_from_slice(&state.stage_relation.to_le_bytes());
    row.record[154..156].copy_from_slice(&source.word_0x96_150.to_le_bytes());
    Some(row)
}

/// Apply only a successful source Alliance impact to the exact Firefly
/// generation that was projected, capturing its new parent's generation.
pub(crate) fn apply_alliance_takeover(
    arena: &mut SourceArena,
    child: SourceEntityHandle,
    row: &EntitySnapshot,
    parent: Option<SourceEntityHandle>,
) -> std::result::Result<bool, String> {
    let slot = child.source_slot;
    if row.index != slot || (row.class, row.model) != (5, FIREFLY_MODEL)
        || row.record[76] != 0 || row.record[77] != 14
        || alliance_projection(arena, slot).is_none_or(|current| current.source_id != row.source_id)
        || arena.handle(slot) != Some(child)
    {
        return Ok(false);
    }
    let parent_slot = u16::from_le_bytes([row.record[44], row.record[45]]);
    let generation = parent.filter(|handle| handle.source_slot == parent_slot)
        .map_or_else(|| arena.slot_generation(parent_slot), |handle| handle.generation);
    let source = arena.objects.authored_class5.iter_mut()
        .find(|source| source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL)
        .ok_or_else(|| format!("Alliance Firefly {slot} lost its typed source"))?;
    source.action = row.action;
    source.word_0x96_150 = row.source_word_96();
    let state = arena.objects.authored_fireflies.iter_mut()
        .find(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Firefly {slot} lost its sidecar"))?;
    state.parent_entity_index = parent_slot;
    state.parent_generation = generation;
    state.word_0x2e = u16::from_le_bytes([row.record[50], row.record[51]]);
    state.alliance_duration = u16::from_le_bytes([row.record[52], row.record[53]]);
    state.stage_var1 = row.record[76];
    state.stage_var2 = row.record[77];
    state.stage_relation = u16::from_le_bytes([row.record[78], row.record[79]]);
    if let Some(parent) = parent.filter(|handle| handle.source_slot == parent_slot) {
        if !arena.bind_creature_parent(child, parent) {
            return Err(format!("Alliance Firefly {slot} lost its parent binding"));
        }
    }
    Ok(true)
}

#[derive(Default)]
pub(crate) struct FireflyAllianceStep {
    pub(crate) retained_for_epilogue: bool,
    pub(crate) spell_feedback: Vec<(u16, u8)>,
}

/// Action154 first performs source motion, before sub_1ED30 reads and
/// decrements an Alliance target. The ordinary attack body must not move the
/// same source a second time after this prelude.
pub(crate) fn move_charge_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    slot: u16,
) -> std::result::Result<(), String> {
    let source_index = arena.objects.authored_class5.iter().position(|row| {
        row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL
            && row.action == FIREFLY_ATTACK_ACTION
    }).ok_or_else(|| format!("Firefly {slot} lost its attack source"))?;
    let state_index = arena.objects.authored_fireflies.iter().position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly {slot} lost its attack sidecar"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    if step_firefly_motion(&mut source, &mut state, terrain) {
        arena.objects.decrement_source_creature_population();
    }
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, source.active, false)?;
    Ok(())
}

/// Undamaged sub_1C560 for the current linked Firefly address. The damage
/// prelude is handled by the family lifecycle before this callback.
fn read_firefly_peer(
    arena: &SourceArena, context: crate::native_world::source_target::Context<'_>, slot: u16,
) -> Result<Option<linked::FireflyPeer>, String> {
    let Some(view) = crate::native_world::source_target::read(arena, context, slot)? else { return Ok(None); };
    let (action, target, linked, actual_speed, maximum_speed) = if let Some(row) = arena.objects.authored_class5.iter().find(|row| {
        row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL
    }) {
        let linked = arena.objects.authored_fireflies.iter().find(|state| state.source_entity_index == slot)
            .map_or(0, |state| state.linked_entity_index);
        (row.action, row.word_0x96_150, linked, row.actual_speed, row.maximum_speed)
    } else {
        let row = &arena.entities[usize::from(slot)];
        (row.action, row.source_word_96(), row.word_32(), row.actual_speed,
         i16::from_le_bytes([row.record[138], row.record[139]]))
    };
    Ok(Some(linked::FireflyPeer {
        source_id: view.source_id, position: view.position, yaw: view.yaw.unwrap_or_default(), life: view.life,
        drawing_enabled: !view.drawing_disabled(), class: view.class, model: view.model,
        action, target, linked, actual_speed, maximum_speed,
    }))
}

pub(crate) fn step_linked_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    source_slot: u16,
    frozen_model19_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<bool, String> {
    let source_index = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == source_slot && source.model == FIREFLY_MODEL
            && source.action == FIREFLY_LINKED_ACTION
    }).ok_or_else(|| format!("linked Firefly {source_slot} lost its current source"))?;
    let state_index = arena.objects.authored_fireflies.iter()
        .position(|state| state.source_entity_index == source_slot)
        .ok_or_else(|| format!("linked Firefly {source_slot} lost its state"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    let parent_slot = state.linked_entity_index;
    if parent_slot == 0 {
        source.action = FIREFLY_ROAM_ACTION;
        arena.objects.authored_class5[source_index] = source;
        return Ok(true);
    }
    let valid = linked::valid_parent(read_firefly_peer(arena, context, parent_slot)?);
    if step_firefly_motion(&mut source, &mut state, terrain) {
        arena.objects.decrement_source_creature_population();
    }
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    crate::world::effects::sync_position(arena, terrain, source_slot, source.position, true, false)?;
    linked::after_motion(
        &mut source, &mut state, valid, frozen_model19_slots, arena.entities[0].position,
        |slot| read_firefly_peer(arena, context, slot),
    )?;
    arena.objects.source_rng.insert(source_slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    Ok(true)
}

/// Complete the undamaged action154 callback in source order. The caller
/// publishes the returned sound, contact and projectile into their existing
/// owners; the family owns its movement and current-target reads here.
pub(crate) fn step_charge_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    slot: u16,
    frozen_model19_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<FireflyAttackStep, String> {
    move_charge_in_arena(arena, terrain, slot)?;
    let target_slot = arena.objects.authored_class5.iter()
        .find(|row| row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL)
        .ok_or_else(|| format!("Firefly {slot} lost its attack source after movement"))?
        .word_0x96_150;
    let summoned = arena.objects.authored_fireflies.iter()
        .find(|state| state.source_entity_index == slot)
        .is_some_and(|state| matches!(state.stage_var2, 13 | 16 | 17));
    let allowed = alliance_attack_target_allowed(arena, slot, target_slot, context)?;
    let target = if allowed {
        match crate::native_world::source_target::read(arena, context, target_slot)? {
            Some(row) if (row.active || summoned) && row.life >= 0 && !row.drawing_disabled() => {
                let yaw = row.yaw.ok_or_else(|| format!("Firefly target {target_slot} has no current yaw"))?;
                Some(FireflyAttackTarget {
                    entity_index: target_slot, class: row.class, model: row.model,
                    position: row.position, yaw, live: true,
                })
            }
            _ => None,
        }
    } else { None };
    let outcome = WorldObjectState::step_authored_firefly_charge_slot(
        arena, slot, target, frozen_model19_slots, context,
    )?;
    if let Some(position) = arena.objects.authored_class5.iter()
        .find(|row| row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL)
        .map(|row| row.position)
    {
        crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    }
    Ok(outcome)
}

pub(crate) fn alliance_blink_bits(remaining: u16, duration: u16, phase: u8, clear: bool) -> u32 {
    if clear {
        return 0;
    }
    let remaining = i32::from(remaining.cast_signed());
    let duration = i32::from(duration.cast_signed());
    let mode = if remaining <= duration - 16 && remaining >= 16 {
        if phase & 0x1c == 16 { phase & 3 } else { 0 }
    } else if phase & 1 != 0 { 0 } else { 2 };
    match mode { 1 | 3 => 0x0200_0000, 2 => 0x0400_0000, _ => 0 }
}

/// Source sub_1E9C0/sub_1ED30 applies the same blink bits to the current
/// word34 child chain. Keep writes with the current actor owner; a reused
/// slot must never resurrect the old raw compatibility row.
pub(crate) fn alliance_blink_children(
    arena: &mut SourceArena,
    slot: u16,
    flags: u32,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<(), String> {
    let child = arena.objects.authored_class5_runtime.iter()
        .find(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Firefly {slot} lost class5 runtime"))?.linked_head;
    alliance_blink_chain(arena, child, flags, context)
}

pub(crate) fn alliance_blink_chain(
    arena: &mut SourceArena,
    mut child: u16,
    flags: u32,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<(), String> {
    let mut remaining = arena.entities.len();
    while child != 0 {
        if remaining == 0 { return Err("Alliance actor has a cyclic blink chain".to_owned()); }
        remaining -= 1;
        let Some(view) = crate::native_world::source_target::read(arena, context, child)? else { break; };
        let next = view.relations.next.ok_or_else(|| format!("Alliance Firefly child {child} has no current next link"))?;
        let kind = match arena.handle(child).and_then(|handle| arena.resolve(handle)) {
            Some(crate::campaign::source_arena::SourceEntityView::Imported(_)) => None,
            Some(crate::campaign::source_arena::SourceEntityView::Dynamic(kind)) => Some(kind),
            None if !view.active => None,
            None => return Err(format!("Alliance child {child} lost its current carrier")),
        };
        let update = |control: &mut u32| *control = (*control & !0x0600_0000) | flags;
        match kind {
            None => {
                let row = &mut arena.entities[usize::from(child)];
                row.set_control_flags((row.control_flags & !0x0600_0000) | flags);
            }
            Some(ArenaObjectKind::BeeCreature) => {
                let row = arena.objects.bee_creatures.iter_mut().find(|row| row.active && row.source_entity_index == child)
                    .ok_or_else(|| format!("Alliance Firefly child {child} lost its Bee carrier"))?;
                update(&mut row.control_flags);
            }
            Some(ArenaObjectKind::AuthoredDragonPart) => {
                let row = arena.objects.authored_dragon_parts.iter_mut().find(|row| row.active && row.source_entity_index == child)
                    .ok_or_else(|| format!("Alliance Firefly child {child} lost its Dragon part"))?;
                update(&mut row.control_flags);
            }
            Some(ArenaObjectKind::AuthoredClass5Model3Child) => {
                let row = arena.objects.authored_class5_model3_children.iter_mut().find(|row| row.active && row.source_entity_index == child)
                    .ok_or_else(|| format!("Alliance Firefly child {child} lost its model3 part"))?;
                update(&mut row.control_flags);
            }
            Some(ArenaObjectKind::AuthoredClass5ArcherChild) => {
                let row = arena.objects.authored_class5_archer_children.iter_mut().find(|row| row.active && row.source_entity_index == child)
                    .ok_or_else(|| format!("Alliance Firefly child {child} lost its Archer part"))?;
                update(&mut row.control_flags);
            }
            Some(ArenaObjectKind::AuthoredClass5) => {
                if let Some(row) = arena.objects.authored_fireflies.iter_mut().find(|row| row.source_entity_index == child) {
                    update(&mut row.control_flags);
                } else if let Some(row) = arena.objects.authored_dragons.iter_mut().find(|row| row.source_entity_index == child) {
                    update(&mut row.control_flags);
                } else if let Some(row) = arena.objects.authored_class5_archer.iter_mut().find(|row| row.source_entity_index == child) {
                    update(&mut row.control_flags);
                } else if let Some(row) = arena.objects.authored_class5_model3.iter_mut().find(|row| row.source_entity_index == child) {
                    update(&mut row.control_flags);
                } else {
                    return Err(format!("Alliance Firefly child {child} has no current class5 control carrier"));
                }
            }
            Some(kind) => return Err(format!("Alliance Firefly child {child} has unsupported current control carrier {kind:?}")),
        }
        child = next;
    }
    Ok(())
}

/// The source target filter is called during action154 as well as the stage
/// callback. It consumes Alliance lifetime even while the Firefly attacks.
pub(crate) fn alliance_attack_target_allowed(
    arena: &mut SourceArena,
    slot: u16,
    target_slot: u16,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<bool, String> {
    let Some(index) = arena.objects.authored_fireflies.iter().position(|row| row.source_entity_index == slot) else {
        return Err(format!("Firefly {slot} lost its sidecar"));
    };
    let state = arena.objects.authored_fireflies[index];
    if state.stage_var2 != 14 { return Ok(true); }
    let phase = arena.objects.authored_class5.iter()
        .find(|row| row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL)
        .ok_or_else(|| format!("Firefly {slot} lost its typed source"))?.source_byte_3e;
    let flags = alliance_blink_bits(state.word_0x2e, state.alliance_duration, phase, false);
    alliance_blink_children(arena, slot, flags, context)?;
    let state = &mut arena.objects.authored_fireflies[index];
    state.control_flags = (state.control_flags & !0x0600_0000) | flags;
    state.word_0x2e = state.word_0x2e.wrapping_sub(1);
    let state = *state;
    if state.word_0x2e.cast_signed() <= 0 { return Ok(false); }
    if state.parent_entity_index == 0 { return Ok(true); }
    let Some(parent) = crate::native_world::source_target::read(arena, context, state.parent_entity_index)?
        else { return Ok(true); };
    if target_slot == state.parent_entity_index { return Ok(false); }
    let target = parent.relations.target.ok_or_else(|| format!("Alliance Firefly parent {} has no current target", state.parent_entity_index))?;
    let selected = if target != 0 { target } else {
        parent.relations.attacker.ok_or_else(|| format!("Alliance Firefly parent {} has no current attacker", state.parent_entity_index))?
    };
    Ok(selected == 0 || selected == target_slot)
}

/// Consume sub_1E9C0 against the same current arena and source target domain
/// as ordinary Firefly visits. Expiry returns the actor to its saved stage;
/// it does not manufacture a summon expiry effect or reclaim the creature.
pub(crate) fn step_alliance_stage_slot(
    arena: &mut SourceArena,
    slot: u16,
    frozen_model19_slots: &[u16],
    terrain: &mut SessionTerrain,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<FireflyAllianceStep, String> {
    let source_index = arena.objects.authored_class5.iter().position(|row|
        row.active && row.source_entity_index == slot && row.model == FIREFLY_MODEL
            && row.action == FIREFLY_STAGE_ACTION)
        .ok_or_else(|| format!("Alliance Firefly {slot} lost its stage source"))?;
    let state_index = arena.objects.authored_fireflies.iter().position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Firefly {slot} lost its sidecar"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    if state.stage_var2 != 14 { return Err(format!("Firefly {slot} is not in Alliance stage14")); }
    state.word_0x2e = state.word_0x2e.wrapping_sub(1);
    let flags = alliance_blink_bits(state.word_0x2e, state.alliance_duration, source.source_byte_3e, false);
    if state.word_0x2e.cast_signed() > 0 {
        state.control_flags = (state.control_flags & !0x0600_0000) | flags;
        alliance_blink_children(arena, slot, flags, context)?;
    }
    let parent = if state.word_0x2e.cast_signed() > 0 && state.parent_entity_index != 0 {
        crate::native_world::source_target::read(arena, context, state.parent_entity_index)?
            .filter(|parent| parent.life > 0)
    } else { None };
    let mut feedback = Vec::new();
    if let Some(parent) = parent {
        let saved_target = source.word_0x96_150;
        source.word_0x96_150 = state.parent_entity_index;
        let runtime_index = arena.objects.authored_class5_runtime.iter()
            .position(|row| row.source_entity_index == slot)
            .ok_or_else(|| format!("Alliance Firefly {slot} lost class5 runtime"))?;
        let attacker = source.pending_word_0x62;
        let mut damaged = attacker != 0;
        if damaged {
            let damage = arena.objects.authored_class5_runtime[runtime_index].pending_damage;
            source.life = source.life.wrapping_sub(damage);
            source.word_0x26 = attacker;
            source.pending_word_0x62 = 0;
            arena.objects.authored_class5_runtime[runtime_index].pending_damage = 0;
            arena.objects.events.push(EconomyEvent::DamageApplied {
                target_entity_index: slot, attacker_entity_index: attacker,
                damage, lethal: source.life < 0,
            });
        } else { source.word_0x26 = 0; }
        let mut child = arena.objects.authored_class5_runtime[runtime_index].linked_head;
        let mut remaining = arena.entities.len();
        while child != 0 {
            if remaining == 0 { return Err(format!("Alliance Firefly {slot} has a cyclic child chain")); }
            remaining -= 1;
            let Some(view) = crate::native_world::source_target::read(arena, context, child)? else { break; };
            if view.life < source.life {
                source.life = view.life;
                source.word_0x26 = view.relations.attacker.ok_or_else(|| format!("Alliance Firefly child {child} has no attacker"))?;
                damaged = true;
                break;
            }
            child = view.relations.next.ok_or_else(|| format!("Alliance Firefly child {child} has no next link"))?;
        }
        if source.life < 0 {
            source.word_0x24 = source.word_0x26;
            state.word_0x2e = 1;
        } else {
            if step_firefly_motion(&mut source, &mut state, terrain) {
                arena.objects.decrement_source_creature_population();
            }
            if damaged {
                let attacker = source.word_0x26;
                let same_family = if attacker == 0 {
                    let sentinel = &arena.entities[0];
                    (sentinel.class, sentinel.model) == (5, FIREFLY_MODEL)
                } else {
                    crate::native_world::source_target::read(arena, context, attacker)?
                        .is_some_and(|peer| (peer.class, peer.model) == (5, FIREFLY_MODEL))
                };
                if attacker != state.parent_entity_index && !same_family {
                    source.word_0x96_150 = attacker;
                    source.action = FIREFLY_ATTACK_ACTION;
                    feedback.push((state.parent_entity_index, 19));
                }
            } else if source.source_byte_3e & 7 == 0 {
                if !state.movement_blocked {
                    source.roll = i16::try_from(crate::heading_for_positions(source.position, parent.position))
                        .expect("Alliance Firefly parent heading fits i16");
                    if source.source_byte_3e & 0x3f == 0 {
                        source.entity_rng = next_rng16(source.entity_rng);
                        let direction = source.entity_rng;
                        source.entity_rng = next_rng16(source.entity_rng);
                        let sign = if direction % 157 < 79 { -1 } else { 1 };
                        let delta = i16::try_from((source.entity_rng & 0xff) + 85).expect("Firefly turn fits i16");
                        source.roll = source.roll.wrapping_add(sign * delta) & 0x07ff;
                    }
                }
                apply_firefly_separation(&mut source, frozen_model19_slots, arena, context, state.entity_id, false)?;
            }
        }
        let parent_target = parent.relations.target.ok_or_else(|| format!("Alliance Firefly parent {} has no target", state.parent_entity_index))?;
        let inherited = if parent_target != 0 { parent_target } else {
            parent.relations.attacker.ok_or_else(|| format!("Alliance Firefly parent {} has no attacker", state.parent_entity_index))?
        };
        source.word_0x96_150 = if inherited != 0 { inherited } else { saved_target };
        if source.word_0x96_150 != 0 {
            if let Some(target) = crate::native_world::source_target::read(arena, context, source.word_0x96_150)? {
                let allied = target.relations.parent == Some(state.parent_entity_index)
                    && target.relations.stage_mode == Some(14);
                if allied || target.life <= 0 || target.drawing_disabled() {
                    source.word_0x96_150 = 0;
                } else if firefly_distance_3d(source.position, target.position) < u32::from(FIREFLY_CLASS_PROPERTIES.target_range) {
                    source.action = FIREFLY_ATTACK_ACTION;
                    feedback.push((state.parent_entity_index, 24));
                }
            }
        }
    } else {
        alliance_blink_children(arena, slot, 0, context)?;
        state.stage_var2 = 10;
        state.stage_var1 = state.stage_relation as u8;
        state.parent_entity_index = 0;
        state.parent_generation = 0;
        state.control_flags &= !0x0600_0000;
        source.word_0x96_150 = 0;
    }
    arena.objects.source_rng.insert(slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, source.active, false)?;
    Ok(FireflyAllianceStep { retained_for_epilogue: true, spell_feedback: feedback })
}

#[derive(Default)]
pub(crate) struct FireflyStageStep {
    pub(crate) retained_for_epilogue: bool,
    pub(crate) spell_feedback: Option<(u16, u8)>,
}

/// Run action 159's parent-bound StageVar 13, 16 and 17 branches.
///
/// `sub_1E320` first moves a boss-launched child towards its launch target;
/// `sub_1E580` then consumes its parent and lifetime on scheduled visits,
/// chooses a class-3 model-0/1 target from the frozen source list, and hides
/// the root only after publishing its real class-10 expiry children. The
/// source scheduler still owns the byte-0x3E tail and next-pass reclaim.
pub(crate) fn step_summoned_stage_slot(
    arena: &mut SourceArena,
    source_slot: u16,
    _players: &[GoatPlayerTarget],
    pass_start_class3_slots: &[u16],
    frozen_model19_slots: &[u16],
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    target_context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<FireflyStageStep, String> {
    let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
        source.active
            && source.drawing_enabled
            && source.source_entity_index == source_slot
            && source.model == FIREFLY_MODEL
            && source.action == FIREFLY_STAGE_ACTION
    }) else {
        return Ok(FireflyStageStep::default());
    };
    let Some(state_index) = arena
        .objects
        .authored_fireflies
        .iter()
        .position(|state| state.source_entity_index == source_slot)
    else {
        return Err(format!(
            "summoned Firefly slot {source_slot} has no runtime sidecar"
        ));
    };

    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    if !matches!(state.stage_var2, 13 | 16 | 17) {
        return Err(format!(
            "parent-bound Firefly slot {source_slot} has unsupported StageVar2 {}",
            state.stage_var2
        ));
    }

    if state.stage_var2 == 17 {
        if step_firefly_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }
        if source.life < 0 {
            source.drawing_enabled = false;
        } else {
            // Unlike sub_1E580, sub_1E320 accepts a target with zero life.
            let target = crate::native_world::source_target::read(
                arena, target_context, source.word_0x96_150,
            )?
                .filter(|row| {
                    source.word_0x96_150 != 0
                        && row.life >= 0
                        && !row.drawing_disabled()
                });
            if let Some(target) = target {
                let position = target.position;
                source.roll =
                    i16::try_from(crate::heading_for_positions(source.position, position))
                        .expect("Firefly launch heading fits i16");
                source.actual_speed = source.actual_speed.wrapping_sub(8);
                if source.actual_speed <= 16 {
                    source.actual_speed = source.minimum_speed;
                    state.stage_var2 = 16;
                }
            } else {
                state.stage_var2 = 16;
            }
        }
        arena
            .objects
            .source_rng
            .insert(source_slot, source.entity_rng);
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
        crate::world::effects::sync_position(
            arena,
            terrain,
            source_slot,
            source.position,
            source.active,
            false,
        )?;
        return Ok(FireflyStageStep { retained_for_epilogue: true, spell_feedback: None });
    }

    let parent_slot = state.parent_entity_index;
    let parent =
        if parent_slot != 0 {
            crate::native_world::source_target::read(arena, target_context, parent_slot)?
        } else {
            None
        }
        .filter(|parent| parent.life >= 0 && !parent.drawing_disabled())
        .map(|parent| FireflyStageTarget {
            source_id: parent.source_id,
            position: parent.position,
        });

    if parent.is_some() && state.stage_var2 == 13 {
        state.word_0x2e = state.word_0x2e.wrapping_sub(1);
    } else if parent.is_none() {
        state.word_0x2e = 0;
    }

    if state.word_0x2e.cast_signed() <= 0 {
        arena.objects.authored_fireflies[state_index] = state;
        let handle = arena
            .handle(source_slot)
            .ok_or_else(|| format!("summoned Firefly slot {source_slot} lost its handle"))?;
        if state.stage_var2 == 13 {
            crate::world::effects::summon_expiry::spawn_visual(arena, terrain, source.position, particles)?;
        }
        let _ = crate::world::effects::allocate(
            arena,
            terrain,
            sim_definition::adapter::mc2_effect_definition(
                crate::level_definition::EffectKind::Impact,
            ),
            source.position,
            particles,
        )?;

        // Effect constructors can consume replacement slots. Only hide the
        // Firefly generation that entered this callback; never disable a new
        // occupant installed at the same numeric slot by an effect producer.
        if arena.resolve(handle).is_some()
            && let Some(current_index) = arena.objects.authored_class5.iter().position(|current| {
                current.active
                    && current.source_entity_index == source_slot
                    && current.model == FIREFLY_MODEL
            })
        {
            let (position, entity_rng) = {
                let current = &mut arena.objects.authored_class5[current_index];
                // Keep the row allocated through the scheduled same-pass
                // byte-0x3E tail. The following source boundary retires it.
                current.drawing_enabled = false;
                (current.position, current.entity_rng)
            };
            arena.objects.source_rng.insert(source_slot, entity_rng);
            crate::world::effects::sync_position(
                arena,
                terrain,
                source_slot,
                position,
                true,
                false,
            )?;
            return Ok(FireflyStageStep { retained_for_epilogue: true, spell_feedback: None });
        }
        return Ok(FireflyStageStep::default());
    }
    let parent = parent.ok_or_else(|| {
        format!("summoned Firefly slot {source_slot} lost its parent before expiry")
    })?;

    let mut target = firefly_live_stage_target(arena, target_context, source.word_0x96_150)?;
    if target.is_none() {
        source.word_0x96_150 = 0;
        if source.source_byte_3e & 7 == 0 {
            target = nearest_firefly_stage_target(
                arena,
                parent,
                pass_start_class3_slots,
                target_context,
            )?;
            source.word_0x96_150 = target.map_or(0, |(slot, _)| slot);
        }
    }

    let acquired_target = target.is_some();
    let movement_target = target.map_or_else(
        || {
            source.word_0x96_150 = parent_slot;
            parent.position
        },
        |(_, target)| target.position,
    );
    // sub_1E700 consumes the damage mailbox only after the parent's timer
    // and expiry check. A lethal hit shortens the stage lifetime; it does not
    // enter the ordinary creature PreKill/Kill actions.
    let runtime_index = arena.objects.authored_class5_runtime.iter()
        .position(|runtime| runtime.source_entity_index == source_slot)
        .ok_or_else(|| format!("summoned Firefly slot {source_slot} has no class-5 runtime"))?;
    let attacker = source.pending_word_0x62;
    let mut damaged = attacker != 0;
    if damaged {
        let damage = arena.objects.authored_class5_runtime[runtime_index].pending_damage;
        source.life = source.life.wrapping_sub(damage);
        source.word_0x26 = attacker;
        source.pending_word_0x62 = 0;
        arena.objects.authored_class5_runtime[runtime_index].pending_damage = 0;
        arena.objects.events.push(EconomyEvent::DamageApplied {
            target_entity_index: source_slot,
            attacker_entity_index: attacker,
            damage,
            lethal: source.life < 0,
        });
    } else {
        source.word_0x26 = 0;
    }
    let mut child = arena.objects.authored_class5_runtime[runtime_index].linked_head;
    let mut remaining_links = arena.entities.len();
    while child != 0 {
        if remaining_links == 0 {
            return Err(format!("summoned Firefly slot {source_slot} has a cyclic child chain"));
        }
        remaining_links -= 1;
        let Some(view) = crate::native_world::source_target::read(arena, target_context, child)? else {
            break;
        };
        if view.life < source.life {
            source.life = view.life;
            source.word_0x26 = view.relations.attacker.ok_or_else(|| {
                format!("summoned Firefly child {child} has no current attacker")
            })?;
            damaged = true;
            break;
        }
        child = view.relations.next.ok_or_else(|| {
            format!("summoned Firefly child {child} has no current child link")
        })?;
    }
    let mut spell_feedback = None;
    if source.life < 0 {
        source.word_0x24 = source.word_0x26;
        state.word_0x2e = 1;
    } else {
        if step_firefly_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }
        if damaged {
            let attacker = source.word_0x26;
            // sub_1E700 dereferences the current address, including address
            // zero, rather than looking only in the typed Firefly list.
            let same_family = if attacker == 0 {
                let sentinel = &arena.entities[0];
                (sentinel.class, sentinel.model) == (5, FIREFLY_MODEL)
            } else {
                crate::native_world::source_target::read(arena, target_context, attacker)?
                    .is_some_and(|peer| (peer.class, peer.model) == (5, FIREFLY_MODEL))
            };
            if !same_family && attacker != parent_slot {
                source.word_0x96_150 = attacker;
                source.action = FIREFLY_ATTACK_ACTION;
                spell_feedback = Some((parent_slot, 19));
            }
        }
    }

    if !acquired_target {
        source.word_0x96_150 = 0;
        state.word_0x2e = state.word_0x2e.wrapping_sub(4);
    }

    if !damaged && source.life >= 0 && source.source_byte_3e & 7 == 0 {
        if !state.movement_blocked {
            source.roll = i16::try_from(crate::heading_for_positions(
                source.position,
                movement_target,
            ))
            .expect("Firefly StageVar heading fits i16");
            if source.source_byte_3e & 0x3f == 0 {
                apply_firefly_wander(&mut source);
            }
        }
        for &peer_slot in frozen_model19_slots {
            let Some(peer) = crate::native_world::source_target::read(arena, target_context, peer_slot)? else {
                continue;
            };
            if peer.source_id != state.entity_id
                && (i32::from(peer.position.x) - i32::from(source.position.x)).abs()
                    < i32::from(source.shift_rot_x)
                && (i32::from(peer.position.y) - i32::from(source.position.y)).abs()
                    < i32::from(source.shift_rot_x)
            {
                source.roll = i16::try_from(crate::heading_for_positions(peer.position, source.position))
                    .expect("Firefly separation heading fits i16");
                break;
            }
        }
    }

    if acquired_target
        && source.source_byte_3e & 7 == 0
        && let Some((_, target)) = target
        && firefly_distance_3d(source.position, target.position) < FIREFLY_CLASS_PROPERTIES.target_range.into()
    {
        source.action = FIREFLY_ATTACK_ACTION;
    }

    arena
        .objects
        .source_rng
        .insert(source_slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    crate::world::effects::sync_position(
        arena,
        terrain,
        source_slot,
        source.position,
        source.active,
        false,
    )?;
    Ok(FireflyStageStep { retained_for_epilogue: source.active, spell_feedback })
}

/// Let the normal source-boundary reclaimer release Fireflies hidden during
/// the preceding action callback. This is called immediately before that
/// reclaimer so the row survives its same-pass scheduler tail.
pub(crate) fn retire_hidden_summoned_stage_at_source_boundary(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
) -> std::result::Result<(), String> {
    let hidden_slots = arena
        .objects
        .authored_fireflies
        .iter()
        .filter(|state| matches!(state.stage_var2, 13 | 16 | 17))
        .map(|state| state.source_entity_index)
        .collect::<std::collections::BTreeSet<_>>();
    let hidden = arena.objects.authored_class5.iter().filter(|source| {
        source.active
            && source.model == FIREFLY_MODEL
            && !source.drawing_enabled
            && (source.action == FIREFLY_KILL_ACTION
                || hidden_slots.contains(&source.source_entity_index))
    }).map(|source| (source.source_entity_index, source.position)).collect::<Vec<_>>();
    for (slot, position) in hidden {
        // Publish the unlink to the terrain head and neighbouring records
        // before the economy releases this address for a future NewEvent.
        crate::world::effects::sync_position(arena, terrain, slot, position, false, false)?;
        if let Some(source) = arena.objects.authored_class5.iter_mut()
            .find(|source| source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL)
        {
            source.active = false;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FireflyStageTarget {
    source_id: u16,
    position: Position,
}

fn firefly_live_stage_target(
    arena: &SourceArena,
    context: crate::native_world::source_target::Context<'_>,
    target_slot: u16,
) -> std::result::Result<Option<(u16, FireflyStageTarget)>, String> {
    let Some(row) = crate::native_world::source_target::read(arena, context, target_slot)? else {
        return Ok(None);
    };
    Ok((target_slot != 0 && row.life > 0 && !row.drawing_disabled()).then_some((
        target_slot,
        FireflyStageTarget {
            source_id: row.source_id,
            position: row.position,
        },
    )))
}

fn nearest_firefly_stage_target(
    arena: &SourceArena,
    parent: FireflyStageTarget,
    pass_start_class3_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<Option<(u16, FireflyStageTarget)>, String> {
    let mut nearest = None;
    let mut nearest_distance = u32::MAX;
    for target_slot in pass_start_class3_slots {
        let Some(row) = crate::native_world::source_target::read(arena, context, *target_slot)? else {
            continue;
        };
        if !matches!(row.model, 0 | 1)
            || row.source_id == parent.source_id
        {
            continue;
        }
        let position = row.position;
        let distance = squared_wrapping_xy_distance(parent.position, position);
        if distance < nearest_distance {
            nearest_distance = distance;
            nearest = Some((
                *target_slot,
                FireflyStageTarget {
                    source_id: row.source_id,
                    position,
                },
            ));
        }
    }
    Ok(nearest)
}

const FIREFLY_STAGE_REACH: i32 = 2_048;
const FIREFLY_GUARD_REACH: i32 = 3_072;
const FIREFLY_LINKED_SEPARATION: i32 = 256;
const FIREFLY_ORBIT_RADIUS: i16 = 2_048;
const FIREFLY_ORBIT_REACHED_DISTANCE: u32 = 1_280;
pub(crate) const FIREFLY_CHARGE_DURATION: i32 = 24;
pub(crate) const FIREFLY_CHARGE_CONTACT_RANGE: u32 = 768;
/// Imported reset roots have source-slot identity, not an authored placement
/// index. Keep that provenance disjoint from the 1,200 authored records.
pub(crate) const IMPORTED_FIREFLY_AUTHORED_INDEX: u16 = u16::MAX;

/// Adopt the already constructed source roots, without rerunning NewEvent or
/// sub_12330. Captured RNG, counters, slots, stage bindings and map links stay
/// authoritative; this only transfers their live ownership to the Firefly.
pub(crate) fn adopt_imported_fireflies(
    arena: &mut crate::campaign::source_arena::SourceArena,
    runtime: &RuntimeSnapshot,
) -> std::result::Result<(), String> {
    let imported = arena
        .entities
        .iter()
        .filter(|row| row.active && row.class == 5 && row.model == FIREFLY_MODEL)
        .filter(|row| {
            !arena
                .objects
                .authored_class5
                .iter()
                .any(|source| source.source_entity_index == row.index)
        })
        .cloned()
        .collect::<Vec<_>>();
    for row in imported {
        let record = row.record_bytes();
        let word = |offset| u16::from_le_bytes([record[offset], record[offset + 1]]);
        let stage_var1 = record[76];
        let stage_var2 = record[77];
        let stage_target = if stage_var1 == 0 {
            Position::default()
        } else {
            let stage = runtime.stage_variables.get(usize::from(stage_var1))
                .ok_or_else(|| format!("imported Firefly {} has absent StageVar {stage_var1}", row.index))?;
            if matches!(stage.kind, 1 | 2) {
                let RuntimeRelation::AxisScalar(point) = stage.relation else {
                    return Err(format!("imported Firefly {} has no StageVar point", row.index));
                };
                Position { x: point as u16, y: (point >> 16) as u16, z: 0 }
            } else {
                Position::default()
            }
        };
        let descriptor_index = row
            .parameter_relation
            .ok_or_else(|| format!("imported Firefly {} has no descriptor", row.index))?;
        arena
            .objects
            .authored_class5
            .push(ImportedCreature {
                source_entity_index: row.index,
                entity_rng: row.entity_rng,
                authored_index: IMPORTED_FIREFLY_AUTHORED_INDEX,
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
                word_0x24: row.word_24(),
                byte_0x3b: row.byte_3b,
                word_0x96_150: row.source_word_96(),
                byte_0x46_70: record[74],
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
            });
        arena
            .objects
            .authored_class5_runtime
            .push(ImportedCreatureRuntime {
                source_entity_index: row.index,
                byte_0x38: record[60],
                xtype: record[69],
                descriptor_index,
                pending_damage: i32::from_le_bytes(
                    record[98..102]
                        .try_into()
                        .expect("imported Firefly damage dword extent"),
                ),
                linked_head: row.word_34(),
            });
        let parent_generation = arena.slot_generation(word(44));
        arena
            .objects
            .authored_fireflies
            .push(AuthoredFireflyRuntime {
                source_entity_index: row.index,
                entity_id: row.source_id,
                authored_index: None,
                linked_entity_index: row.word_32(),
                control_flags: row.control_flags,
                byte_0x38: record[60],
                xtype: record[69],
                descriptor_index,
                stage_var1,
                stage_var2,
                stage_target,
                movement_blocked: row.control_flags & 0x0004_0000 != 0,
                parent_entity_index: word(44),
                parent_generation,
                word_0x2e: word(50),
                alliance_duration: word(52),
                stage_relation: word(78),
            });
        arena.objects.source_rng.insert(row.index, row.entity_rng);
        arena
            .objects
            .source_owner
            .insert(row.index, row.source_player_entity_index());
        let old = &mut arena.entities[usize::from(row.index)];
        old.active = false;
        old.record[2] = 0;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyAttackTarget {
    pub(crate) entity_index: u16,
    pub(crate) class: u8,
    pub(crate) model: u8,
    pub(crate) position: Position,
    pub(crate) yaw: i16,
    pub(crate) live: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct FireflyAttackStep {
    pub(crate) live: bool,
    pub(crate) sound_id: Option<u16>,
    pub(crate) contact: Option<FireflyContact>,
    pub(crate) fireball: Option<FireflyFireballLaunch>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyContact {
    pub(crate) target_entity_index: u16,
    pub(crate) attacker_entity_index: u16,
    pub(crate) damage: i32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyFireballLaunch {
    pub(crate) owner_entity_index: u16,
    pub(crate) target_entity_index: u16,
    pub(crate) target_class: u8,
    pub(crate) target_model: u8,
    pub(crate) constructor_position: Position,
    pub(crate) position: Position,
    pub(crate) target_position: Position,
    pub(crate) yaw: i16,
    pub(crate) pitch: i16,
    pub(crate) payload: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireflyStageRoute {
    pub(crate) stage_var1: u8,
    pub(crate) stage_var2: u8,
    pub(crate) target: Position,
}

/// Bind the authored route only after the real constructor has allocated the
/// actor. sub_12330 advances its shared counter even when thinning rejects it.
pub(crate) fn bind_authored_stage_in_arena(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    slot: u16,
    stage_index: u8,
) -> std::result::Result<(), String> {
    let source_index = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL
    }).ok_or_else(|| format!("authored Firefly {slot} lost its source"))?;
    let state_index = arena.objects.authored_fireflies.iter()
        .position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("authored Firefly {slot} lost its stage state"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    let mut index = state.stage_var1 as i8;
    let mut mode = state.stage_var2 as i8;
    crate::native_world::creatures::stage_route::Route {
        model: FIREFLY_MODEL, position: source.position,
        action: &mut source.action, index: &mut index, mode: &mut mode,
        relation: &mut state.stage_relation,
    }.bind(runtime, stage_index);
    state.stage_var1 = index as u8;
    state.stage_var2 = mode as u8;
    state.stage_target = if matches!(state.stage_var2, 1 | 2) {
        let stage = runtime.stage_variables.get(usize::from(state.stage_var1))
            .ok_or_else(|| format!("Firefly {slot} lost bound StageVar {}", state.stage_var1))?;
        let RuntimeRelation::AxisScalar(point) = stage.relation else {
            return Err(format!("Firefly {slot} bound a point without coordinates"));
        };
        Position { x: point as u16, y: (point >> 16) as u16, z: 0 }
    } else { Position::default() };
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    Ok(())
}

/// Apply the shared source StageVar prepass to the frozen model-19 list.
/// Actor relations are read from the current carrier, never a retained raw
/// shadow; the route itself owns the source binding counter and thinning.
pub(crate) fn prepare_stage_pass_in_arena(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    frozen_model19_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<(), String> {
    for &slot in frozen_model19_slots {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
            source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL
        }) else { continue; };
        let Some(state_index) = arena.objects.authored_fireflies.iter()
            .position(|state| state.source_entity_index == slot) else { continue; };
        let mut source = arena.objects.authored_class5[source_index];
        let mut state = arena.objects.authored_fireflies[state_index];
        let old_index = state.stage_var1;
        let old_mode = state.stage_var2;
        let mut index = state.stage_var1 as i8;
        let mut mode = state.stage_var2 as i8;
        let mut error = None;
        crate::native_world::creatures::stage_route::Route {
            model: FIREFLY_MODEL,
            position: source.position,
            action: &mut source.action,
            index: &mut index,
            mode: &mut mode,
            relation: &mut state.stage_relation,
        }.prepare(runtime, |target| {
            match crate::native_world::source_target::read(arena, context, target) {
                Ok(Some(view)) => view.life < 0 || view.drawing_disabled(),
                Ok(None) => false,
                Err(e) => { error = Some(e); false }
            }
        });
        if let Some(error) = error { return Err(error); }
        state.stage_var1 = index as u8;
        state.stage_var2 = mode as u8;
        if state.stage_var1 != old_index || state.stage_var2 != old_mode {
            state.stage_target = if matches!(state.stage_var2, 1 | 2) {
                let stage = runtime.stage_variables.get(usize::from(state.stage_var1))
                    .ok_or_else(|| format!("Firefly {slot} lost bound StageVar {}", state.stage_var1))?;
                let RuntimeRelation::AxisScalar(point) = stage.relation else {
                    return Err(format!("Firefly {slot} bound a point without coordinates"));
                };
                Position { x: point as u16, y: (point >> 16) as u16, z: 0 }
            } else { Position::default() };
        }
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
    }
    Ok(())
}

/// Source sub_1D8C0 (actor follow) and sub_1E1C0 (wander) for modes 3–9.
/// The source actor list is frozen, but each candidate is read at its current
/// address after this Firefly's movement.
pub(crate) fn step_actor_stage_in_arena(
    arena: &mut SourceArena,
    runtime: &RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    slot: u16,
    frozen_models: &[Vec<u16>; 29],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<bool, String> {
    let source_index = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL
            && source.action == FIREFLY_STAGE_ACTION
    }).ok_or_else(|| format!("Firefly {slot} lost its stage source"))?;
    let state_index = arena.objects.authored_fireflies.iter()
        .position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly {slot} lost its stage state"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    if !matches!(state.stage_var2, 3..=9) {
        return Err(format!("Firefly {slot} has no actor-stage callback for {}", state.stage_var2));
    }
    let stage = if matches!(state.stage_var2, 3..=5) {
        Some(runtime.stage_variables.get(usize::from(state.stage_var1)).copied()
            .filter(|_| state.stage_var1 != 0)
            .ok_or_else(|| format!("Firefly {slot} has no actor-stage descriptor"))?)
    } else {
        None
    };
    if step_firefly_motion(&mut source, &mut state, terrain) {
        arena.objects.decrement_source_creature_population();
    }
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, true, false)?;
    if source.source_byte_3e & 7 == 0 {
        let mut actor = None;
        if matches!(state.stage_var2, 3..=5) {
            let stage = stage.expect("actor-follow modes validated their descriptor");
            let target_slot = if stage.flags as u8 & 2 == 0 {
                match stage.relation {
                    RuntimeRelation::LiveEntity(slot) | RuntimeRelation::LiveEntityIndex(slot) => slot,
                    _ => 0,
                }
            } else {
                if state.stage_relation == 0 {
                    if stage.flags as u8 & 1 != 0 {
                        for &peer in &frozen_models[usize::from(FIREFLY_MODEL)] {
                            let Some(view) = crate::native_world::source_target::read(arena, context, peer)? else { continue; };
                            if view.relations.stage_index == Some(state.stage_var1)
                                && let Some(relation) = view.relations.stage_relation.filter(|&value| value != 0)
                            {
                                state.stage_relation = relation;
                                break;
                            }
                        }
                    }
                    if state.stage_relation == 0 {
                        if let RuntimeRelation::AxisScalar(model) = stage.relation {
                            let mut nearest = None;
                            let mut best_distance = u32::MAX;
                            if let Some(slots) = frozen_models.get(model as usize) {
                                for &candidate in slots {
                                    if let Some(view) = crate::native_world::source_target::read(arena, context, candidate)? {
                                        let distance = squared_wrapping_xy_distance(source.position, view.position);
                                        if distance < best_distance {
                                            best_distance = distance;
                                            nearest = Some(candidate);
                                        }
                                    }
                                }
                            }
                            state.stage_relation = nearest.unwrap_or(0);
                        }
                    }
                }
                state.stage_relation
            };
            actor = crate::native_world::source_target::read(arena, context, target_slot)?;
        }
        if let Some(target) = actor {
            if !state.movement_blocked {
                source.roll = crate::heading_for_positions(source.position, target.position) as i16;
                if source.source_byte_3e & 0x3f == 0 { apply_firefly_wander(&mut source); }
            }
            apply_firefly_separation(&mut source, &frozen_models[usize::from(FIREFLY_MODEL)],
                arena, context, state.entity_id, false)?;
            if let Some(shape) = target.collision {
                let width = i32::from(source.shift_rot_x) + i32::from(shape.half_width);
                if (i32::from(target.position.x) - i32::from(source.position.x)).abs() < width
                    && (i32::from(target.position.y) - i32::from(source.position.y)).abs() < width
                {
                    source.roll = crate::heading_for_positions(target.position, source.position) as i16;
                }
            }
            let attack = match state.stage_var2 {
                3 => Some(target),
                4 => match target.relations.target {
                    Some(target_slot) => crate::native_world::source_target::read(arena, context, target_slot)?,
                    None => None,
                },
                _ => None,
            };
            if let Some(target) = attack
                && firefly_distance_3d(source.position, target.position) <= u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
            {
                source.word_0x96_150 = target.slot;
                state.stage_var2 = 10;
                source.action = FIREFLY_ATTACK_ACTION;
                source.byte_0x46_70 = 0;
            }
        } else if source.source_byte_3e & 15 == 0 && !state.movement_blocked {
            source.entity_rng = next_rng16(source.entity_rng);
            source.roll = source.roll.wrapping_add((source.entity_rng % 113 + 142) as i16) & 0x07ff;
        }
    }
    arena.objects.source_rng.insert(slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_fireflies[state_index] = state;
    Ok(true)
}

/// sub_1D7C0/sub_1D700 still inspect the bound actor after their common
/// damage prefix returns; that tail must not move or acquire a new binding.
pub(crate) fn finish_stage_hit_in_arena(
    arena: &mut SourceArena,
    runtime: &RuntimeSnapshot,
    slot: u16,
    mode: u8,
    frozen_class3_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<(), String> {
    if !matches!(mode, 2..=4) { return Err(format!("Firefly {slot} has invalid post-hit mode {mode}")); }
    let source_index = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == slot && source.model == FIREFLY_MODEL
    }).ok_or_else(|| format!("Firefly {slot} lost its post-hit source"))?;
    let state_index = arena.objects.authored_fireflies.iter()
        .position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Firefly {slot} lost its post-hit state"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_fireflies[state_index];
    if mode == 2 {
        acquire_firefly_guard_target(&mut source, &mut state, arena, frozen_class3_slots, context)?;
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
        return Ok(());
    }
    if source.source_byte_3e & 7 != 0 { return Ok(()); }
    let stage = runtime.stage_variables.get(usize::from(state.stage_var1))
        .filter(|_| state.stage_var1 != 0)
        .ok_or_else(|| format!("Firefly {slot} lost its post-hit descriptor"))?;
    let actor_slot = if stage.flags as u8 & 2 != 0 {
        state.stage_relation
    } else {
        match stage.relation {
            RuntimeRelation::LiveEntity(slot) | RuntimeRelation::LiveEntityIndex(slot) => slot,
            _ => 0,
        }
    };
    let Some(actor) = crate::native_world::source_target::read(arena, context, actor_slot)? else {
        return Ok(());
    };
    let target = if mode == 3 {
        Some(actor)
    } else if let Some(target) = actor.relations.target {
        crate::native_world::source_target::read(arena, context, target)?
    } else { None };
    if let Some(target) = target
        && firefly_distance_3d(source.position, target.position) <= u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
    {
        source.word_0x96_150 = target.slot;
        state.stage_var2 = 10;
        source.action = FIREFLY_ATTACK_ACTION;
        source.byte_0x46_70 = 0;
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct FireflyLifecycleStep {
    pub(crate) handled: bool,
    pub(crate) retained_for_epilogue: bool,
    pub(crate) pre_kill_credit: Option<u16>,
    pub(crate) post_stage_scan: Option<u8>,
    pub(crate) death_due: bool,
}

/// Current child-chain outcome after the direct mailbox write, and the
/// source class/model at the resulting attacker address.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FireflyDamageObservation {
    child: Option<(i32, u16)>,
    attacker_is_firefly: bool,
}

impl FireflyDamageObservation {
    pub(crate) fn without_child(attacker_is_firefly: bool) -> Self {
        Self { child: None, attacker_is_firefly }
    }
}

/// Run the family lifecycle against the current source address. The death
/// constructors can replace that address, so allocation and the final hide
/// must share the SourceArena rather than an economy-only free stack.
pub(crate) fn step_lifecycle_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    source_slot: u16,
    players: &[GoatPlayerTarget],
) -> std::result::Result<FireflyLifecycleStep, String> {
    // sub_1BD90 consumes the mailbox and the current word34 chain before
    // deciding whether the idle peer scan can run. Child attackers can be
    // zero, so this cannot be represented by synthesizing a damage mailbox.
    if let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == source_slot
            && source.model == FIREFLY_MODEL && source.action == FIREFLY_IDLE_ACTION
    }) {
        let runtime_index = arena.objects.authored_class5_runtime.iter()
            .position(|row| row.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly {source_slot} has no class-5 runtime"))?;
        let mut source = arena.objects.authored_class5[source_index];
        let attacker = source.pending_word_0x62;
        let mut damaged = attacker != 0;
        source.word_0x26 = attacker;
        if damaged {
            let damage = arena.objects.authored_class5_runtime[runtime_index].pending_damage;
            source.life = source.life.wrapping_sub(damage);
            source.pending_word_0x62 = 0;
            arena.objects.authored_class5_runtime[runtime_index].pending_damage = 0;
            arena.objects.events.push(EconomyEvent::DamageApplied {
                target_entity_index: source_slot, attacker_entity_index: attacker,
                damage, lethal: source.life < 0,
            });
        }
        let mut child = arena.objects.authored_class5_runtime[runtime_index].linked_head;
        let mut remaining = arena.entities.len();
        while child != 0 {
            if remaining == 0 {
                return Err(format!("idle Firefly {source_slot} has a cyclic child chain"));
            }
            remaining -= 1;
            let Some(view) = crate::native_world::source_target::read(
                arena, crate::native_world::source_target::Context::default(), child,
            )? else { break; };
            if view.life < source.life {
                source.life = view.life;
                source.word_0x26 = view.relations.attacker.ok_or_else(||
                    format!("idle Firefly child {child} has no attacker"))?;
                damaged = true;
                break;
            }
            child = view.relations.next.ok_or_else(||
                format!("idle Firefly child {child} has no next link"))?;
        }
        if source.life < 0 {
            source.word_0x24 = source.word_0x26;
            source.action = FIREFLY_PRE_KILL_ACTION;
        } else if damaged {
            source.word_0x96_150 = source.word_0x26;
            source.action = FIREFLY_ATTACK_ACTION;
            source.byte_0x46_70 = 0;
        }
        if damaged || source.life < 0 {
            crate::ground_creature_motion::relax_to_terrain(
                &mut source.position, terrain, FIREFLY_CLASS_PROPERTIES.ground_clearance, FIREFLY_CLASS_PROPERTIES.descent,
            );
            arena.objects.authored_class5[source_index] = source;
            return Ok(FireflyLifecycleStep {
                handled: true, retained_for_epilogue: true,
                pre_kill_credit: None, post_stage_scan: None, death_due: false,
            });
        }
        arena.objects.authored_class5[source_index] = source;
    }
    let mut linked_parent_reaction = None;
    let observation = if let Some(source) = arena.objects.authored_class5.iter().find(|source| {
        source.active && source.source_entity_index == source_slot && source.model == FIREFLY_MODEL
    }).copied() {
        let state = arena.objects.authored_fireflies.iter()
            .find(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly {source_slot} has no runtime sidecar"))?;
        let eligible = matches!(source.action, FIREFLY_ROAM_ACTION | FIREFLY_ATTACK_ACTION)
            || (source.action == FIREFLY_LINKED_ACTION && state.linked_entity_index != 0)
            || (source.action == FIREFLY_STAGE_ACTION && matches!(state.stage_var2, 1..=9));
        if eligible {
            let runtime = arena.objects.authored_class5_runtime.iter()
                .find(|runtime| runtime.source_entity_index == source_slot)
                .ok_or_else(|| format!("Firefly {source_slot} has no class-5 runtime"))?;
            let mut life = source.life;
            let mut attacker = source.pending_word_0x62;
            if attacker != 0 {
                life = life.wrapping_sub(runtime.pending_damage);
            }
            let mut link = runtime.linked_head;
            let mut visited = 0_usize;
            let mut child = None;
            while link != 0 {
                if visited >= arena.entities.len() {
                    return Err(format!("Firefly {source_slot} has a cyclic child chain"));
                }
                visited += 1;
                let view = crate::native_world::source_target::read(
                    arena, crate::native_world::source_target::Context::default(), link,
                )?.ok_or_else(|| format!("Firefly child address {link} is invalid"))?;
                // A self-link sees the source fields already written by the
                // mailbox prelude, not the callback-entry snapshot.
                let (child_life, child_attacker) = if link == source_slot {
                    (life, attacker)
                } else {
                    (view.life, view.relations.attacker.unwrap_or(0))
                };
                if child_life < life {
                    attacker = child_attacker;
                    child = Some((child_life, attacker));
                    break;
                }
                link = view.relations.next.unwrap_or(0);
            }
            let attacker_is_firefly = if attacker == 0 {
                let sentinel = &arena.entities[0];
                (sentinel.class, sentinel.model) == (5, FIREFLY_MODEL)
            } else {
                crate::native_world::source_target::read(
                    arena, crate::native_world::source_target::Context::default(), attacker,
                )?.is_some_and(|view| (view.class, view.model) == (5, FIREFLY_MODEL))
            };
            if source.action == FIREFLY_LINKED_ACTION
                && (source.pending_word_0x62 != 0 || child.is_some() || life < 0)
            {
                let parent_slot = state.linked_entity_index;
                let parent_valid = crate::native_world::source_target::read(
                    arena, crate::native_world::source_target::Context::default(), parent_slot,
                )?.is_some_and(|parent| {
                    parent.life >= 0 && !parent.drawing_disabled()
                        && (parent.class, parent.model) == (5, FIREFLY_MODEL)
                });
                if parent_valid {
                    linked_parent_reaction = Some((parent_slot, attacker));
                }
            }
            Some(FireflyDamageObservation { child, attacker_is_firefly })
        } else {
            None
        }
    } else {
        None
    };
    // sub_1C560 writes the current linked parent before its own hit/death
    // transition. A self-link aliases the actor, whose final action wins.
    if let Some((parent_slot, attacker)) = linked_parent_reaction.filter(|(parent, _)| *parent != source_slot) {
        if let Some(parent) = arena.objects.authored_class5.iter_mut().find(|row| {
            row.active && row.source_entity_index == parent_slot && row.model == FIREFLY_MODEL
        }) {
            parent.word_0x96_150 = attacker;
            parent.action = FIREFLY_ATTACK_ACTION;
            if let Some(state) = arena.objects.authored_fireflies.iter_mut()
                .find(|state| state.source_entity_index == parent_slot)
            {
                state.linked_entity_index = 0;
            }
        } else {
            let parent = &mut arena.entities[usize::from(parent_slot)];
            parent.set_source_word_96(attacker);
            parent.record[54..56].copy_from_slice(&0_u16.to_le_bytes());
            parent.set_source_action(FIREFLY_ATTACK_ACTION);
        }
    }
    let result = arena.objects.step_authored_firefly_lifecycle_slot(
        source_slot, players, terrain, observation,
    )?;
    if let Some((parent_slot, attacker)) = linked_parent_reaction
        && parent_slot == source_slot
        && let Some(source) = arena.objects.authored_class5.iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
    {
        source.word_0x96_150 = attacker;
    }
    if !result.death_due {
        return Ok(result);
    }
    let original = arena.handle(source_slot)
        .ok_or_else(|| format!("Firefly death lost source handle at {source_slot}"))?;
    let source = *arena.objects.authored_class5.iter()
        .find(|source| source.active && source.source_entity_index == source_slot && source.model == FIREFLY_MODEL)
        .ok_or_else(|| format!("Firefly death lost typed source at {source_slot}"))?;
    if source.mana > 0 {
        let rng = next_rng16(source.entity_rng);
        arena.objects.authored_class5.iter_mut()
            .find(|row| row.active && row.source_entity_index == source_slot)
            .expect("the source was read above").entity_rng = rng;
        arena.objects.source_rng.insert(source_slot, rng);
        let owner = arena.objects.source_owner(source_slot);
        crate::world::effects::spawn_death_mana_sphere(
            arena, terrain, source_slot, source.position, source.yaw, source.mana, owner,
        )?;
        crate::world::effects::clear_replacement_mana_owner(arena, source_slot)?;
        arena.objects.source_owner.insert(source_slot, 0);
    }
    let current = crate::native_world::source_target::read(
        arena, crate::native_world::source_target::Context::default(), source_slot,
    )?.ok_or_else(|| format!("Firefly death lost current source address {source_slot}"))?;
    let burst = if current.control_flags & 0x10_0000 == 0 {
        crate::world::effects::spawn_death_burst(
            arena, terrain, particles, source_slot, current.position, current.source_id,
        )?
    } else { None };
    if !crate::world::effects::hide_birth_replacement(arena, source_slot, burst)? {
        if arena.resolve(original).is_none() {
            return Err(format!("Firefly death cannot hide replacement at source slot {source_slot}"));
        }
        arena.objects.authored_class5.iter_mut()
            .find(|row| row.active && row.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly death lost typed source at {source_slot}"))?
            .drawing_enabled = false;
        arena.objects.authored_fireflies.iter_mut()
            .find(|row| row.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly death lost state at {source_slot}"))?
            .control_flags |= ENTITY_DRAW_DISABLED_BIT;
    }
    Ok(result)
}

impl WorldObjectState {
    pub(crate) fn allocate_authored_firefly(
        &mut self,
        authored_index: u16,
        position: Position,
        route: FireflyStageRoute,
        max_life: u32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        let max_life = i32::try_from(max_life).ok().filter(|value| *value > 0)?;
        let source_entity_index = self.allocate_slot()?;
        self.initialize_authored_firefly_at_slot(
            source_entity_index,
            Some(authored_index),
            position,
            Some(route),
            max_life,
            terrain,
        )
    }

    /// Construct an ordinary Firefly when sub_12100 finds no active route.
    /// The source constructor leaves its stage fields zero and action 153.
    pub(crate) fn allocate_authored_firefly_unbound(
        &mut self,
        authored_index: u16,
        position: Position,
        max_life: u32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        let max_life = i32::try_from(max_life).ok().filter(|value| *value > 0)?;
        let slot = self.allocate_slot()?;
        self.initialize_authored_firefly_at_slot(
            slot,
            Some(authored_index),
            position,
            None,
            max_life,
            terrain,
        )
    }

    /// Run the canonical Firefly constructor after the shared source arena has
    /// already selected this slot. Summon producers use this path so allocation
    /// provenance, the Firefly RNG/counter sequence, and typed row creation all
    /// refer to one source entity.
    pub(crate) fn initialize_authored_firefly_at_slot(
        &mut self,
        source_entity_index: u16,
        authored_index: Option<u16>,
        position: Position,
        route: Option<FireflyStageRoute>,
        max_life: i32,
        _terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if max_life <= 0 {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let initial_rng = self.new_event_rng(source_entity_index);
        let source_byte_3e = self.class5_model19_constructor_phase;
        self.class5_model19_constructor_phase = source_byte_3e.wrapping_add(1);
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
            self.release_slot(source_entity_index, None);
            return None;
        }
        // `NewEvent_4A050` zeroes the raw player/source-owner relation. A
        // reclaimed slot may still have a prior carrier entry in this typed
        // arena, so clear it before publishing the new Firefly row.
        self.source_owner.insert(source_entity_index, 0);
        let (source, runtime, firefly) = portable::construct(
            source_entity_index, authored_index, position, route, max_life, initial_rng, source_byte_3e,
        );
        self.source_rng.insert(source_entity_index, source.entity_rng);
        self.authored_class5.push(source);
        self.authored_class5_runtime.push(runtime);
        self.authored_fireflies.push(firefly);
        Some(source)
    }

    /// Submit one `sub_10C80(a2 = 0)` mailbox write to a live Firefly root.
    pub(crate) fn submit_authored_firefly_damage(
        &mut self,
        target_slot: u16,
        damage: i32,
        attacker: u16,
    ) -> bool {
        if damage <= 0 || attacker == 0 || !self.map_chains.is_linked(target_slot) {
            return false;
        }
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.drawing_enabled
                && source.life >= 0
                && source.source_entity_index == target_slot
                && source.source_entity_index != attacker
                && source.model == FIREFLY_MODEL
        }) else {
            return false;
        };
        let Some(runtime) = self
            .authored_class5_runtime
            .iter_mut()
            .find(|state| state.source_entity_index == target_slot)
        else {
            return false;
        };
        let source = &mut self.authored_class5[source_index];
        runtime.pending_damage = if source.pending_word_0x62 == 0 {
            damage
        } else {
            runtime.pending_damage.wrapping_add(damage)
        };
        source.pending_word_0x62 = attacker;
        true
    }

    /// Consume one Firefly damage mailbox or action-156/157 death visit.
    /// The shared scheduler remains the sole byte-0x3E epilogue owner.
    pub(crate) fn step_authored_firefly_lifecycle_slot(
        &mut self,
        source_slot: u16,
        _players: &[GoatPlayerTarget],
        terrain: &SessionTerrain,
        observation: Option<FireflyDamageObservation>,
    ) -> std::result::Result<FireflyLifecycleStep, String> {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.source_entity_index == source_slot && source.model == FIREFLY_MODEL
        }) else {
            return Ok(FireflyLifecycleStep::default());
        };
        let runtime_index = self
            .authored_class5_runtime
            .iter()
            .position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly source slot {source_slot} has no class-5 runtime"))?;
        let firefly_index = self
            .authored_fireflies
            .iter()
            .position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Firefly source slot {source_slot} has no runtime sidecar"))?;
        let source = &self.authored_class5[source_index];
        let attacker = observation.and_then(|value| value.child.map(|(_, attacker)| attacker))
            .unwrap_or(source.pending_word_0x62);
        let attacker_is_firefly = self.authored_class5.iter().any(|peer| {
            peer.active && peer.source_entity_index == attacker && peer.model == FIREFLY_MODEL
        });
        portable::lifecycle(
            &mut self.authored_class5[source_index],
            &self.authored_class5_runtime[runtime_index],
            &mut self.authored_fireflies[firefly_index],
            terrain, observation, |_| attacker_is_firefly, &mut self.events,
        )
    }

    /// The point-patrol and attack-rebind branches of
    /// `sub_12500 -> sub_12410 -> sub_12330`.
    /// Follow one link per pre-dispatch pass, including the destination's
    /// binding counter and thinning rule, rather than ending every patrol.
    pub(crate) fn advance_authored_firefly_stage_rows(
        &mut self,
        runtime: &mut RuntimeSnapshot,
    ) -> std::result::Result<(), String> {
        let mut slots = self
            .authored_fireflies
            .iter()
            .map(|state| state.source_entity_index)
            .collect::<Vec<_>>();
        // The source class/model list is rebuilt in numeric entity order.
        // This matters when several arrivals bind a thinned destination.
        slots.sort_unstable();
        for source_slot in slots {
            let Some(source_index) = self.authored_class5.iter().position(|source| {
                source.active
                    && source.drawing_enabled
                    && source.life >= 0
                    && source.source_entity_index == source_slot
                    && source.model == FIREFLY_MODEL
                    && !matches!(source.action & 7, 4 | 5)
            }) else {
                continue;
            };
            let state_index = self
                .authored_fireflies
                .iter()
                .position(|state| state.source_entity_index == source_slot)
                .expect("Firefly source slot came from its runtime row");
            let state = self.authored_fireflies[state_index];
            if matches!(state.stage_var2, 13 | 14 | 16 | 17) {
                if !matches!(self.authored_class5[source_index].action & 7, 2 | 6) {
                    self.authored_class5[source_index].action = FIREFLY_STAGE_ACTION;
                }
                continue;
            }
            let rebind = state.stage_var2 == 10;
            if state.stage_var1 == 0
                || !matches!(state.stage_var2, 1 | 10)
                || (rebind && matches!(self.authored_class5[source_index].action & 7, 2 | 6))
            {
                continue;
            }
            let stage = runtime
                .stage_variables
                .get(usize::from(state.stage_var1))
                .copied()
                .ok_or_else(|| format!("Firefly StageVar {} is absent", state.stage_var1))?;
            if !rebind && stage.kind != 1 {
                return Err(format!(
                    "Firefly patrol StageVar {} has kind {}",
                    state.stage_var1, stage.kind
                ));
            }
            let position = self.authored_class5[source_index].position;
            let point = match stage.relation {
                RuntimeRelation::AxisScalar(point) => point,
                _ if rebind => 0,
                _ => return Err(format!("Firefly StageVar {} has no patrol point", state.stage_var1)),
            };
            let dx = i32::from((point as u16).wrapping_sub(position.x).cast_signed()).abs();
            let dy = i32::from(
                ((point >> 16) as u16)
                    .wrapping_sub(position.y)
                    .cast_signed(),
            )
            .abs();
            if !rebind && (dx > FIREFLY_STAGE_REACH || dy > FIREFLY_STAGE_REACH) {
                continue;
            }

            let next = if rebind {
                state.stage_var1
            } else {
                stage.word_2 as u8
            };
            let mut route = None;
            if next != 0 {
                let destination = runtime
                    .stage_variables
                    .get(usize::from(next))
                    .copied()
                    .ok_or_else(|| format!("Firefly next StageVar {next} is absent"))?;
                let phase = (destination.word_2 >> 8) as u8 & 3;
                if !runtime.advance_stage_variable_counter(next) {
                    return Err(format!(
                        "Firefly StageVar {next} has no lossless binding counter carrier"
                    ));
                }
                let rejected = match destination.flags as u8 & 0x60 {
                    0x20 => phase == 3,
                    0x40 => phase & 1 != 0,
                    0x60 => phase != 0,
                    _ => false,
                };
                if !rejected {
                    let point = match destination.relation {
                        RuntimeRelation::AxisScalar(point) => point,
                        _ if !matches!(destination.kind, 1 | 2) => 0,
                        _ => return Err(format!("Firefly next StageVar {next} has no patrol point")),
                    };
                    route = Some((
                        destination.kind as u8,
                        Position {
                            x: point as u16,
                            y: (point >> 16) as u16,
                            z: 0,
                        },
                        if destination.kind == 6 { point as u16 } else { 0 },
                    ));
                }
            }
            let state = &mut self.authored_fireflies[state_index];
            if let Some((kind, target, relation)) = route {
                state.stage_var1 = next;
                state.stage_var2 = kind;
                state.stage_target = target;
                state.stage_relation = relation;
                self.authored_class5[source_index].action = FIREFLY_STAGE_ACTION;
            } else {
                state.stage_var1 = 0;
                state.stage_var2 = 0;
                state.stage_relation = 0;
                self.authored_class5[source_index].action = FIREFLY_ROAM_ACTION;
            }
        }
        Ok(())
    }

}

pub(crate) fn step_stage_in_arena(
        arena: &mut SourceArena,
        terrain: &SessionTerrain,
        source_slot: u16,
        frozen_model19_slots: &[u16],
        frozen_class3_slots: &[u16],
        context: crate::native_world::source_target::Context<'_>,
    ) -> Result<bool, String> {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_STAGE_ACTION
        }) else {
            return Ok(false);
        };
        let Some(state_index) = arena.objects
            .authored_fireflies
            .iter()
            .position(|state| state.source_entity_index == source_slot)
        else {
            return Ok(false);
        };
        let mut source = arena.objects.authored_class5[source_index];
        let mut state = arena.objects.authored_fireflies[state_index];
        if !matches!(state.stage_var2, 1 | 2 | 10) {
            // sub_1D5D0 does nothing for unlisted modes. The arena wrapper
            // handles actor/wander modes 3–9 and parent-owned modes elsewhere.
            return Ok(true);
        }
        if state.stage_var2 == 10 {
            // sub_1E040 selects the family's attack action without moving.
            source.action = FIREFLY_ATTACK_ACTION;
            arena.objects.authored_class5[source_index] = source;
            return Ok(true);
        }
        // sub_1DBF0 tests the signed axis words before choosing its movement
        // body. Kind 2 guards this point; it does not finish on arrival.
        let guarding = state.stage_var2 == 2;
        let at_guard_point = guarding
            && (i32::from(state.stage_target.x.cast_signed())
                - i32::from(source.position.x.cast_signed()))
            .abs()
                <= FIREFLY_GUARD_REACH
            && (i32::from(state.stage_target.y.cast_signed())
                - i32::from(source.position.y.cast_signed()))
            .abs()
                <= FIREFLY_GUARD_REACH;
        if step_firefly_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }

        let outcome = (|| -> Result<(), String> {
        if at_guard_point {
            // Firefly descriptor88 has source byte32=1: sub_1E1C0 admits
            // motion, then draws once every sixteen visits when unblocked.
            if source.source_byte_3e & 15 == 0 && !state.movement_blocked {
                source.entity_rng = next_rng16(source.entity_rng);
                source.roll = source.roll.wrapping_add(
                    i16::try_from(source.entity_rng % 113 + 142)
                        .expect("Firefly guard turn fits i16"),
                ) & 0x07ff;
            }
        } else if source.source_byte_3e & 7 == 0 {
            if !state.movement_blocked {
                source.roll = i16::try_from(crate::heading_for_positions(
                    source.position,
                    state.stage_target,
                ))
                .expect("Firefly stage heading fits i16");
                if source.source_byte_3e & 0x3f == 0 {
                    source.entity_rng = next_rng16(source.entity_rng);
                    let direction = source.entity_rng;
                    source.entity_rng = next_rng16(source.entity_rng);
                    let sign = if direction % 157 < 79 { -1 } else { 1 };
                    let delta = i16::try_from((source.entity_rng & 0x00ff) + 85)
                        .expect("Firefly wander delta fits i16");
                    source.roll = source.roll.wrapping_add(sign * delta) & 0x07ff;
                }
            }
            apply_firefly_separation(&mut source, frozen_model19_slots, arena, context,
                state.entity_id, true)?;
        }

        if guarding {
            acquire_firefly_guard_target(&mut source, &mut state, arena, frozen_class3_slots, context)?;
        }
        Ok(())
        })();

        arena.objects.source_rng.insert(source_slot, source.entity_rng);
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
        let map_ok = arena.objects.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok();
        outcome?;
        Ok(map_ok)
    }

/// `sub_25590 -> sub_1BD90`: idle Fireflies do not move horizontally.
pub(crate) fn step_idle_in_arena(
        arena: &mut SourceArena,
        terrain: &SessionTerrain,
        source_slot: u16,
        frozen_model19_slots: &[u16],
        context: crate::native_world::source_target::Context<'_>,
    ) -> Result<bool, String> {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
            source.active && source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL && source.action == FIREFLY_IDLE_ACTION
        }) else { return Ok(false); };
        let Some(state_index) = arena.objects.authored_fireflies.iter()
            .position(|state| state.source_entity_index == source_slot) else { return Ok(false); };
        let mut source = arena.objects.authored_class5[source_index];
        let mut state = arena.objects.authored_fireflies[state_index];
        source.word_0x26 = 0;
        let scan = (|| -> Result<(), String> {
        if source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period == 0 {
            if let Some(peer) = nearest_unlinked_firefly(
                source, frozen_model19_slots, arena, context, true,
            )? {
                state.linked_entity_index = peer;
                source.action = FIREFLY_LINKED_ACTION;
            }
        }
        Ok(())
        })();
        crate::ground_creature_motion::relax_to_terrain(
            &mut source.position, terrain, FIREFLY_CLASS_PROPERTIES.ground_clearance, FIREFLY_CLASS_PROPERTIES.descent,
        );
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
        scan?;
        Ok(true)
    }

pub(crate) fn step_roam_in_arena(
        arena: &mut SourceArena,
        terrain: &SessionTerrain,
        source_slot: u16,
        frozen_model19_slots: &[u16],
        frozen_class3_slots: &[u16],
        context: crate::native_world::source_target::Context<'_>,
    ) -> Result<bool, String> {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_ROAM_ACTION
        }) else {
            return Ok(false);
        };
        let Some(state_index) = arena.objects
            .authored_fireflies
            .iter()
            .position(|state| state.source_entity_index == source_slot)
        else {
            return Ok(false);
        };
        let mut source = arena.objects.authored_class5[source_index];
        let mut state = arena.objects.authored_fireflies[state_index];
        if step_firefly_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }

        let scan = portable::roam_scan(&mut source, &mut state,
            |source| nearest_class3_current(*source, arena, frozen_class3_slots, context, true),
            |source| nearest_unlinked_firefly(*source, frozen_model19_slots, arena, context, false),
        );

        arena.objects.source_rng.insert(source_slot, source.entity_rng);
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_fireflies[state_index] = state;
        let map_ok = arena.objects.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok();
        scan?;
        Ok(map_ok)
    }

impl WorldObjectState {
    /// Undamaged `HitFirebug_25610` orbit and charge branch for a live
    /// class-5/model-19/action-154 row. Substates 4/5 emit a request for
    /// the existing class-9 Fireball producer.
    pub(crate) fn step_authored_firefly_charge_slot(
        arena: &mut SourceArena,
        source_slot: u16,
        target: Option<FireflyAttackTarget>,
        frozen_model19_slots: &[u16],
        context: crate::native_world::source_target::Context<'_>,
    ) -> std::result::Result<FireflyAttackStep, String> {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_ATTACK_ACTION
        }) else {
            return Ok(FireflyAttackStep::default());
        };
        let Some(state_index) = arena.objects
            .authored_fireflies
            .iter()
            .position(|state| state.source_entity_index == source_slot)
        else {
            return Err(format!(
                "Firefly source slot {source_slot} has no runtime sidecar"
            ));
        };

        let mut source = arena.objects.authored_class5[source_index];
        let state = arena.objects.authored_fireflies[state_index];

        let mut result = portable::charge(&mut source, &state, target, |source| {
            apply_firefly_separation(source, frozen_model19_slots, arena, context, state.entity_id, false)
        })?;
        result.live = arena.objects.commit_authored_firefly_step(source_index, state_index, source, state);
        Ok(result)
    }

    fn commit_authored_firefly_step(
        &mut self,
        source_index: usize,
        state_index: usize,
        source: ImportedCreature,
        state: AuthoredFireflyRuntime,
    ) -> bool {
        self.source_rng
            .insert(source.source_entity_index, source.entity_rng);
        self.authored_class5[source_index] = source;
        self.authored_fireflies[state_index] = state;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source.source_entity_index,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    /// Stage geometry and cadence for the package patrol or, separately, an
    /// unbound roam state for the action-153 -> action-155 callback test.
    /// The latter is a controlled generic behavior check: the package's
    /// stage-8/9/10 patrol does not naturally end at its first point.
    #[cfg(test)]
    pub(crate) fn stage_authored_firefly_peer_roam_prerequisite_for_test(
        &mut self,
        roam_slot: u16,
        peer_slot: u16,
        unbound_roam: bool,
    ) -> bool {
        let Some(stage_target) = self
            .authored_fireflies
            .iter()
            .find(|state| state.source_entity_index == roam_slot)
            .map(|state| state.stage_target)
        else {
            return false;
        };
        if !self
            .authored_fireflies
            .iter()
            .any(|state| state.source_entity_index == peer_slot)
        {
            return false;
        }

        for state in &mut self.authored_fireflies {
            state.linked_entity_index = 0;
            state.movement_blocked = false;
            if unbound_roam
                && (state.source_entity_index == roam_slot || state.source_entity_index == peer_slot)
            {
                state.stage_var1 = 0;
                state.stage_var2 = 0;
            }
        }
        let mut remote_ordinal = 0_u16;
        for source in self
            .authored_class5
            .iter_mut()
            .filter(|source| source.model == FIREFLY_MODEL)
        {
            source.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
            source.yaw = 0;
            source.roll = 0;
            match source.source_entity_index {
                slot if slot == roam_slot => {
                    source.action = if unbound_roam {
                        FIREFLY_ROAM_ACTION
                    } else {
                        FIREFLY_STAGE_ACTION
                    };
                    source.source_byte_3e = 70;
                    source.position = stage_target;
                }
                slot if slot == peer_slot => {
                    source.action = FIREFLY_ROAM_ACTION;
                    source.source_byte_3e = 1;
                    source.position = Position {
                        x: stage_target.x.wrapping_add(2_048),
                        ..stage_target
                    };
                }
                _ => {
                    source.action = FIREFLY_STAGE_ACTION;
                    remote_ordinal = remote_ordinal.wrapping_add(1);
                    source.position = Position {
                        y: stage_target
                            .y
                            .wrapping_add(10_000_u16.wrapping_add(remote_ordinal * 1_000)),
                        ..stage_target
                    };
                }
            }
        }
        let seeds = self
            .authored_class5
            .iter()
            .filter(|source| source.model == FIREFLY_MODEL)
            .map(|source| RenderableMapSeed {
                entity_index: source.source_entity_index,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .collect::<Vec<_>>();
        seeds
            .into_iter()
            .all(|seed| self.map_chains.sync_entity(seed).is_ok())
    }

    /// Stage only elapsed source cadence for the action-155 boundary test.
    #[cfg(test)]
    pub(crate) fn stage_authored_firefly_phase_prerequisite_for_test(
        &mut self,
        source_slot: u16,
        phase: u8,
    ) -> bool {
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_LINKED_ACTION
        }) else {
            return false;
        };
        source.source_byte_3e = phase;
        true
    }

    /// Stage only geometry, cadence, and private RNG for the real-package
    /// action-153 player acquisition -> action-154 charge test. The ordinary
    /// scheduler still owns target acquisition, every attack callback, sound,
    /// contact mailbox routing, and phase epilogues.
    #[cfg(test)]
    pub(crate) fn stage_authored_firefly_charge_prerequisite_for_test(
        &mut self,
        source_slot: u16,
        player_position: Position,
        player_yaw: i16,
    ) -> bool {
        if !self.authored_class5.iter().any(|source| {
            source.source_entity_index == source_slot && source.model == FIREFLY_MODEL
        }) || !self
            .authored_fireflies
            .iter()
            .any(|state| state.source_entity_index == source_slot)
        {
            return false;
        }

        let mut position = player_position;
        crate::move_entity(&mut position, player_yaw, 0, FIREFLY_ORBIT_RADIUS);
        let toward_player = player_yaw.wrapping_add(1_024) & 0x07ff;
        let mut remote_ordinal = 0_u16;
        let mut seeds = Vec::new();
        for source in self
            .authored_class5
            .iter_mut()
            .filter(|source| source.model == FIREFLY_MODEL)
        {
            if source.source_entity_index == source_slot {
                source.action = FIREFLY_ROAM_ACTION;
                source.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
                source.entity_rng = 739;
                source.source_byte_3e = 70;
                // sub_68C70 decrements this before the callback; leave the
                // scan gate nonzero on the staged decision visit.
                source.source_byte_39 = 2;
                source.word_0x96_150 = 0;
                source.byte_0x46_70 = 0;
                source.dword_0x10 = 0;
                source.position = position;
                source.yaw = toward_player;
                source.roll = toward_player;
            } else {
                remote_ordinal = remote_ordinal.wrapping_add(1);
                source.position = Position {
                    x: player_position
                        .x
                        .wrapping_add(12_000_u16.wrapping_add(remote_ordinal * 1_000)),
                    y: player_position.y.wrapping_add(12_000),
                    z: player_position.z,
                };
            }
            seeds.push(RenderableMapSeed {
                entity_index: source.source_entity_index,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            });
        }
        for state in &mut self.authored_fireflies {
            state.linked_entity_index = 0;
            state.movement_blocked = false;
            if state.source_entity_index == source_slot {
                state.stage_var1 = 0;
                state.stage_var2 = 0;
            }
        }
        self.source_rng.insert(source_slot, 739);
        seeds
            .into_iter()
            .all(|seed| self.map_chains.sync_entity(seed).is_ok())
    }

    /// Stage only the real charging Firefly's geometry for the strict
    /// action-154 contact boundary. The scheduler still owns movement, the
    /// altitude clamp, mailbox publication, player consumption, and phase.
    #[cfg(test)]
    pub(crate) fn stage_authored_firefly_contact_geometry_for_test(
        &mut self,
        source_slot: u16,
        target_position: Position,
    ) -> bool {
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_ATTACK_ACTION
                && source.byte_0x46_70 == 8
        }) else {
            return false;
        };
        source.position = target_position;
        let seed = RenderableMapSeed {
            entity_index: source_slot,
            active: source.active,
            x: source.position.x,
            y: source.position.y,
        };
        self.map_chains.sync_entity(seed).is_ok()
    }

    /// Stage only the geometry, state-5 selector, and 35-tick cadence for a
    /// real package Firefly. The ordinary action-154 callback still moves the
    /// creature, aims, allocates the shared class-9 projectile, updates the
    /// target, and takes the common source epilogue.
    #[cfg(test)]
    pub(crate) fn stage_authored_firefly_fireball_prerequisite_for_test(
        &mut self,
        source_slot: u16,
        target_position: Position,
    ) -> bool {
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.source_entity_index == source_slot
                && source.model == FIREFLY_MODEL
                && source.action == FIREFLY_ATTACK_ACTION
                && source.word_0x96_150 != 0
        }) else {
            return false;
        };
        source.byte_0x46_70 = 5;
        source.source_byte_3e = 140;
        source.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
        source.position = Position {
            x: target_position.x.wrapping_add(4_096),
            y: target_position.y,
            z: target_position.z,
        };
        source.yaw = i16::try_from(crate::heading_for_positions(
            source.position,
            target_position,
        ))
        .expect("Firefly firing prerequisite heading fits i16");
        source.roll = source.yaw;
        let seed = RenderableMapSeed {
            entity_index: source_slot,
            active: source.active,
            x: source.position.x,
            y: source.position.y,
        };
        self.map_chains.sync_entity(seed).is_ok()
    }
}

fn acquire_firefly_guard_target(
    source: &mut ImportedCreature,
    state: &mut AuthoredFireflyRuntime,
    arena: &SourceArena,
    frozen_class3_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> Result<(), String> {
    if source.action != FIREFLY_STAGE_ACTION
        || state.stage_var2 != 2
        || source.source_byte_39 == 0
        || source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period != 0
    {
        return Ok(());
    }
    if let Some(target) = nearest_class3_current(*source, arena, frozen_class3_slots, context, false)? {
        source.word_0x96_150 = target;
        state.stage_var2 = 10;
        source.action = FIREFLY_ATTACK_ACTION;
        // AddFirebug05_13_25D50's same-call epilogue.
        source.byte_0x46_70 = 0;
    }
    Ok(())
}

fn nearest_class3_current(
    source: ImportedCreature,
    arena: &SourceArena,
    frozen_class3_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
    wrap_x: bool,
) -> Result<Option<u16>, String> {
    let mut nearest = None;
    let mut nearest_distance = u32::MAX;
    for &slot in frozen_class3_slots {
        let Some(target) = crate::native_world::source_target::read(arena, context, slot)? else { continue; };
        if let Some(distance) = portable::class3_distance(&source, target.position, target.control_flags, wrap_x)
            && distance < nearest_distance {
            nearest = Some(slot);
            nearest_distance = distance;
        }
    }
    Ok(nearest)
}

fn leave_firefly_link(source: &mut ImportedCreature, state: &mut AuthoredFireflyRuntime) {
    source.action = FIREFLY_ROAM_ACTION;
    state.linked_entity_index = 0;
}

fn step_firefly_motion(
    source: &mut ImportedCreature, state: &mut AuthoredFireflyRuntime, terrain: &SessionTerrain,
) -> bool {
    portable::motion(source, state, terrain)
}

fn apply_firefly_wander(source: &mut ImportedCreature) {
    portable::wander(source);
}

use crate::combat::collision::squared_wrapping_xy_distance;

fn firefly_distance_3d(left: Position, right: Position) -> u32 {
    let dx = i32::from(right.x.wrapping_sub(left.x).cast_signed());
    let dy = i32::from(right.y.wrapping_sub(left.y).cast_signed());
    let dz = i32::from(right.z.wrapping_sub(left.z));
    crate::legacy_sqrt(
        dx.wrapping_mul(dx)
            .cast_unsigned()
            .wrapping_add(dy.wrapping_mul(dy).cast_unsigned())
            .wrapping_add(dz.wrapping_mul(dz).cast_unsigned()),
    )
}

fn nearest_unlinked_firefly(
    source: ImportedCreature,
    frozen_model19_slots: &[u16],
    arena: &SourceArena,
    context: crate::native_world::source_target::Context<'_>,
    peer_to_source: bool,
) -> Result<Option<u16>, String> {
    let mut nearest = None;
    let mut nearest_distance = u32::MAX;
    for &slot in frozen_model19_slots {
        if slot == source.source_entity_index { continue; }
        if crate::native_world::source_target::read_word32(arena, context, slot)? != Some(0) { continue; }
        let Some(peer) = crate::native_world::source_target::read(arena, context, slot)? else { continue; };
        if let Some(distance) = portable::peer_distance(&source, peer.position, peer_to_source)
            && distance < nearest_distance {
            nearest = Some(slot);
            nearest_distance = distance;
        }
    }
    Ok(nearest)
}

fn apply_firefly_separation(
    source: &mut ImportedCreature,
    frozen_model19_slots: &[u16],
    arena: &SourceArena,
    context: crate::native_world::source_target::Context<'_>,
    source_id: u16,
    signed_axes: bool,
) -> Result<(), String> {
    for &slot in frozen_model19_slots {
        let Some(peer) = crate::native_world::source_target::read(arena, context, slot)? else {
            continue;
        };
        if let Some(heading) = portable::separation_heading(
            source, source_id, peer.source_id, peer.position, signed_axes,
        ) {
            source.roll = heading;
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "firefly/tests.rs"]
mod tests;

/// Mutable state specific to authored class-5/model-19 Fireflies. The generic
/// class-5 root remains the source entity authority; this sidecar carries the
/// StageVar, descriptor, movement, and peer-link fields used by their actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredFireflyRuntime {
    pub source_entity_index: u16,
    /// Source `id_0x1A`; distinct from the player/mana owner at word 0x94.
    pub entity_id: u16,
    /// Authored record identity, absent for imported and summoned Fireflies.
    pub authored_index: Option<u16>,
    /// Source parentId word (compact source record offset 44).
    pub parent_entity_index: u16,
    /// Generation of the parent when the child was created.
    pub parent_generation: u32,
    /// Source word_0x2E countdown (compact source record offset 50).
    pub word_0x2e: u16,
    /// Source word_0x30, the original Alliance duration used for blinking.
    pub alliance_duration: u16,
    /// Source word_0x4A, preserving the stage to restore after Alliance.
    pub stage_relation: u16,
    /// Source `word_0x32`, the Firefly peer-follow relation. This is not the
    /// class-5 child-chain `word_0x34` carried by the generic runtime state.
    pub linked_entity_index: u16,
    pub control_flags: u32,
    pub byte_0x38: u8,
    pub xtype: u8,
    pub descriptor_index: u16,
    pub stage_var1: u8,
    pub stage_var2: u8,
    pub stage_target: Position,
    pub movement_blocked: bool,
}
