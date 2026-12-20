//! Campaign bindings for dragon.
use super::*;

pub(crate) const DRAGON_STAGE_ACTION: u8 = 7;

pub(crate) const DRAGON_LIFE: i32 = DRAGON_CLASS_PROPERTIES.max_life;

/// Source-only bindings consumed by the Dragon constructor and attack
/// producer. The gameplay properties are independent of these MC2 indices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Mc2DragonAssets {
    pub(super) descriptor: u16,
    pub(super) root_particle: u16,
    pub(super) first_part_particle: u16,
    pub(super) attack_sound: u16,
}

pub(super) const MC2_DRAGON_ASSETS: Mc2DragonAssets = Mc2DragonAssets {
    descriptor: 71,
    root_particle: 40,
    first_part_particle: 19,
    attack_sound: 8,
};

/// Transfer reset roots before the pass captures its class lists. Collect the
/// source addresses first, as adopting one root can alter arena projections.
pub(crate) fn adopt_imported_before_source_lists(
    arena: &mut SourceArena,
    particles: &[ParticleParameter],
) -> std::result::Result<(), String> {
    let roots = arena
        .entities
        .iter()
        .filter(|row| {
            row.active
                && row.class == 5
                && row.model == DRAGON_MODEL
                && (1..=7).contains(&row.action)
                && arena.live_arena_kind(row.index).is_none()
        })
        .map(|row| row.index)
        .collect::<Vec<_>>();
    for slot in roots {
        adopt_imported(arena, slot, particles)?;
    }
    Ok(())
}

/// Adopt a reset-imported Dragon and its current body into the existing
/// scheduled carriers. This is a representation transfer, not NewEvent:
/// source slots, generations, gameplay fields, map links and RNG values stay
/// put. The old raw shadow's synthetic active marker is cleared on handoff.
pub(crate) fn adopt_imported(
    arena: &mut SourceArena,
    root_slot: u16,
    particles: &[ParticleParameter],
) -> std::result::Result<bool, String> {
    use crate::campaign::source_arena::SourceEntityView;

    let Some(handle) = arena.handle(root_slot) else { return Ok(false) };
    if handle.generation != 0 { return Ok(false); }
    let Some(SourceEntityView::Imported(root)) = arena.resolve(handle) else { return Ok(false) };
    if !root.active || root.class != 5 || root.model != DRAGON_MODEL
        || !matches!(root.action, 1 | 2 | 3 | 4 | 5 | 7)
        || root.source_id != root_slot
    {
        return Ok(false);
    }

    fn word(row: &EntitySnapshot, offset: usize) -> u16 {
        u16::from_le_bytes([row.record[offset], row.record[offset + 1]])
    }
    fn signed_word(row: &EntitySnapshot, offset: usize) -> i16 {
        i16::from_le_bytes([row.record[offset], row.record[offset + 1]])
    }
    fn particle(row: &EntitySnapshot, particles: &[ParticleParameter]) -> std::result::Result<u16, String> {
        let index = row.particle_parameter_index
            .ok_or_else(|| format!("imported Dragon {} has no source particle", row.index))?;
        if particles.get(usize::from(index)).is_none() {
            return Err(format!("imported Dragon {} has invalid particle {index}", row.index));
        }
        Ok(index)
    }

    let root_particle = particle(root, particles)?;
    let descriptor = root.parameter_relation
        .ok_or_else(|| format!("imported Dragon {root_slot} has no source descriptor"))?;
    let parent = word(root, 44);
    let parent_generation = arena.objects.slot_generation(parent);
    let source = ImportedCreature {
        source_entity_index: root_slot,
        entity_rng: root.entity_rng,
        authored_index: u16::MAX,
        model: root.model,
        action: root.action,
        minimum_speed: signed_word(root, 136),
        maximum_speed: signed_word(root, 138),
        actual_speed: root.actual_speed,
        max_life: root.max_life,
        life: root.life,
        mana: root.mana,
        max_mana: root.max_mana,
        subspell_index: root.subspell_index,
        dword_0x10: root.source_dword_10(),
        pending_word_0x62: root.source_upkeep_word_62(),
        word_0x26: root.word_26(),
        word_0x24: root.word_24(),
        byte_0x3b: root.byte_3b,
        word_0x96_150: root.source_word_96(),
        byte_0x46_70: root.record[74],
        particle_index: root_particle,
        source_byte_3e: root.phase,
        source_byte_39: root.record[61],
        yaw: root.yaw,
        pitch: root.pitch,
        roll: root.source_roll(),
        fov: root.fov,
        shift_rot_x: root.array_pitch(),
        shift_rot_y: root.array_fov(),
        position: root.position,
        phase: root.phase,
        drawing_enabled: !root.drawing_disabled(),
        active: root.active,
    };
    let runtime = ImportedCreatureRuntime {
        source_entity_index: root_slot,
        byte_0x38: root.record[60],
        xtype: root.record[69],
        descriptor_index: descriptor,
        pending_damage: root.source_upkeep_payload(),
        linked_head: word(root, 56),
    };
    let dragon = AuthoredDragonRuntime {
        source_entity_index: root_slot,
        entity_id: root.source_id,
        stage_var1: root.record[76],
        stage_var2: root.record[77],
        stage_relation: word(root, 78),
        parent_entity_index: parent,
        parent_generation,
        stage_remaining: signed_word(root, 50),
        alliance_duration: word(root, 52),
        linked_entity_index: word(root, 54),
        word_0x36: signed_word(root, 58),
        control_flags: root.control_flags,
        font_type_index: root.font_type_index,
        dodge_remaining: signed_word(root, 48),
        render_yaw: root.array_yaw(),
        render_pitch: root.array_pitch(),
        render_roll: root.array_roll(),
        render_fov: root.array_fov(),
        // The movement result is computed during the current callback before
        // it is consumed; it is not a retained word in the source record.
        movement_blocked: false,
    };
    let mut parts = Vec::new();
    let mut next = runtime.linked_head;
    let mut previous = root_slot;
    let mut seen = std::collections::BTreeSet::new();
    while next != 0 {
        if !seen.insert(next) || parts.len() >= DRAGON_PART_COUNT {
            return Err(format!("imported Dragon {root_slot} has a cyclic or oversized body at {next}"));
        }
        let part_handle = arena.handle(next)
            .ok_or_else(|| format!("imported Dragon {root_slot} lost body slot {next}"))?;
        let Some(SourceEntityView::Imported(row)) = arena.resolve(part_handle) else {
            return Err(format!("imported Dragon {root_slot} body slot {next} is not its raw occupant"));
        };
        if !row.active || row.class != 5 || row.model != DRAGON_MODEL
            || !matches!(row.action, DRAGON_PART_ACTION | DRAGON_KILL_ACTION)
            || row.source_id != root_slot || word(row, 54) != previous
        {
            return Err(format!("imported Dragon {root_slot} has invalid body link {previous}->{next}"));
        }
        let part = AuthoredDragonPart {
            source_entity_index: next,
            root_authored_index: u16::MAX,
            entity_id: row.source_id,
            entity_rng: row.entity_rng,
            control_flags: row.control_flags,
            parent_entity_index: word(row, 44),
            previous_entity_index: word(row, 54),
            next_entity_index: word(row, 56),
            word_0x36: signed_word(row, 58),
            pending_word_0x62: row.source_upkeep_word_62(),
            pending_damage: row.source_upkeep_payload(),
            word_0x24: row.word_24(),
            word_0x26: row.word_26(),
            model: row.model,
            action: row.action,
            source_byte_3e: row.phase,
            source_byte_39: row.record[61],
            max_life: row.max_life,
            life: row.life,
            mana: row.mana,
            subspell_index: row.subspell_index,
            particle_index: particle(row, particles)?,
            yaw: row.yaw,
            pitch: row.pitch,
            roll: row.source_roll(),
            fov: row.fov,
            render_yaw: row.array_yaw(),
            render_pitch: row.array_pitch(),
            render_roll: row.array_roll(),
            render_fov: row.array_fov(),
            position: row.position,
            drawing_enabled: !row.drawing_disabled(),
            active: row.active,
        };
        previous = next;
        next = part.next_entity_index;
        parts.push((part, row.source_player_entity_index()));
    }
    let root_owner = root.source_player_entity_index();
    let mut transferred = Vec::with_capacity(parts.len() + 1);
    transferred.push(root_slot);
    transferred.extend(parts.iter().map(|(part, _)| part.source_entity_index));
    // Validation above completes before the first write. These sidecars
    // mirror the existing source values without allocating or drawing RNG.
    arena.objects.source_rng.insert(root_slot, source.entity_rng);
    arena.objects.source_owner.insert(root_slot, root_owner);
    for (part, owner) in parts {
        arena.objects.source_rng.insert(part.source_entity_index, part.entity_rng);
        arena.objects.source_owner.insert(part.source_entity_index, owner);
        arena.objects.authored_dragon_parts.push(part);
    }
    arena.objects.authored_class5.push(source);
    arena.objects.authored_class5_runtime.push(runtime);
    arena.objects.authored_dragons.push(dragon);
    for slot in transferred {
        let raw = &mut arena.entities[usize::from(slot)];
        raw.active = false;
        raw.record[2] = 0;
    }
    Ok(true)
}

/// Project the current body occupants through their own source particles and
/// pose. The root is already projected by the shared class-5 owner.
pub(crate) fn presentation_candidates(
    arena: &SourceArena,
) -> Vec<(u16, u16, u16, i16, Position, u32)> {
    arena.objects.authored_dragon_parts.iter()
        .filter(|part| part.active && part.drawing_enabled
            && part.control_flags & (ENTITY_DRAW_DISABLED_BIT | 0x21) == 0)
        .map(|part| (part.source_entity_index, part.entity_id, part.particle_index,
            part.yaw, part.position, part.control_flags))
        .collect()
}

/// Read the current target carrier for sub_1C310. The target can be any
/// source actor, not only a player; zero-life actors remain valid here.
pub(crate) fn current_attack_target(
    arena: &SourceArena,
    context: crate::native_world::source_target::Context<'_>,
    target_slot: u16,
) -> std::result::Result<Option<GoatPlayerTarget>, String> {
    if target_slot == 0 {
        return Ok(None);
    }
    Ok(crate::native_world::source_target::read(arena, context, target_slot)?
        .filter(|target| target.life >= 0 && !target.drawing_disabled())
        .map(|target| GoatPlayerTarget {
            entity_index: target_slot,
            position: target.position,
            control_flags: target.control_flags,
        }))
}

/// `sub_1C310` consumes damage and moves before it reads word96's current
/// fixed-address actor. Keep that order even when the target is the Dragon.
pub(crate) fn step_attack_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    source_slot: u16,
    frozen_model0_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<DragonAttackStep, String> {
    let source_index = arena.objects.authored_class5.iter().position(|source| {
        source.active && source.source_entity_index == source_slot
            && source.model == DRAGON_MODEL && source.action == DRAGON_ATTACK_ACTION
    }).ok_or_else(|| format!("Dragon {source_slot} lost its attack source"))?;
    let state_index = arena.objects.authored_dragons.iter()
        .position(|state| state.source_entity_index == source_slot)
        .ok_or_else(|| format!("Dragon {source_slot} lost its sidecar"))?;
    let runtime_index = arena.objects.authored_class5_runtime.iter()
        .position(|state| state.source_entity_index == source_slot)
        .ok_or_else(|| format!("Dragon {source_slot} lost its class-5 runtime"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_dragons[state_index];
    let mut runtime = arena.objects.authored_class5_runtime[runtime_index];
    let damaged = consume_dragon_damage(&mut source, &mut runtime,
        &arena.objects.authored_dragon_parts, terrain);
    if !damaged && step_dragon_motion(&mut source, &mut state, terrain) {
        arena.objects.decrement_source_creature_population();
    }
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_dragons[state_index] = state;
    arena.objects.authored_class5_runtime[runtime_index] = runtime;
    crate::world::effects::sync_position(arena, terrain, source_slot, source.position, true, false)?;
    if damaged {
        return Ok(DragonAttackStep { live: true, fireball: None });
    }
    let allowed = alliance_attack_target_allowed(arena, source_slot, source.word_0x96_150, context)?;
    let target = if allowed {
        current_attack_target(arena, context, source.word_0x96_150)?
    } else { None };
    arena.objects.step_authored_dragon_attack_slot(
        source_slot, target, frozen_model0_slots, terrain, true,
    )
}

/// Live Dragon fields read and written by the Alliance terminal. The raw
/// arena packet is only a projection; movement and stage remain typed here.
pub(crate) fn alliance_projection(arena: &SourceArena, slot: u16) -> Option<EntitySnapshot> {
    let handle = arena.handle(slot)?;
    if !matches!(arena.resolve(handle), Some(crate::campaign::source_arena::SourceEntityView::Dynamic(
        ArenaObjectKind::AuthoredClass5
    ))) { return None; }
    let source = arena.objects.authored_class5.iter().find(|row|
        row.active && row.source_entity_index == slot && row.model == DRAGON_MODEL)?;
    let state = arena.objects.authored_dragons.iter().find(|row| row.source_entity_index == slot)?;
    let mut row = arena.entities.get(usize::from(slot))?.clone();
    row.active = true;
    row.record[2] = 1;
    row.source_id = state.entity_id;
    row.record[30..32].copy_from_slice(&state.entity_id.to_le_bytes());
    row.class = 5;
    row.model = DRAGON_MODEL;
    row.record[67] = 5;
    row.record[68] = DRAGON_MODEL;
    row.set_source_action(source.action);
    row.set_position(source.position);
    row.set_life(source.life);
    row.set_control_flags((state.control_flags & !0x400) | if source.drawing_enabled { 0 } else { 0x400 });
    row.record[44..46].copy_from_slice(&state.parent_entity_index.to_le_bytes());
    row.record[50..52].copy_from_slice(&state.stage_remaining.to_le_bytes());
    row.record[52..54].copy_from_slice(&state.alliance_duration.to_le_bytes());
    row.record[76] = state.stage_var1;
    row.record[77] = state.stage_var2;
    row.record[78..80].copy_from_slice(&state.stage_relation.to_le_bytes());
    row.record[154..156].copy_from_slice(&source.word_0x96_150.to_le_bytes());
    Some(row)
}

pub(crate) fn apply_alliance_takeover(
    arena: &mut SourceArena,
    child: SourceEntityHandle,
    row: &EntitySnapshot,
    parent: Option<SourceEntityHandle>,
) -> std::result::Result<bool, String> {
    let slot = child.source_slot;
    if row.index != slot || (row.class, row.model) != (5, DRAGON_MODEL)
        || row.record[76] != 0 || row.record[77] != 14
        || arena.handle(slot) != Some(child)
        || alliance_projection(arena, slot).is_none_or(|current| current.source_id != row.source_id)
    { return Ok(false); }
    let parent_slot = u16::from_le_bytes([row.record[44], row.record[45]]);
    let generation = parent.filter(|handle| handle.source_slot == parent_slot)
        .map_or_else(|| arena.slot_generation(parent_slot), |handle| handle.generation);
    let source = arena.objects.authored_class5.iter_mut().find(|source|
        source.active && source.source_entity_index == slot && source.model == DRAGON_MODEL)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its typed source"))?;
    source.action = row.action;
    source.word_0x96_150 = row.source_word_96();
    let state = arena.objects.authored_dragons.iter_mut().find(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its sidecar"))?;
    state.parent_entity_index = parent_slot;
    state.parent_generation = generation;
    state.stage_remaining = i16::from_le_bytes([row.record[50], row.record[51]]);
    state.alliance_duration = u16::from_le_bytes([row.record[52], row.record[53]]);
    state.stage_var1 = row.record[76];
    state.stage_var2 = row.record[77];
    state.stage_relation = u16::from_le_bytes([row.record[78], row.record[79]]);
    if let Some(parent) = parent.filter(|handle| handle.source_slot == parent_slot) {
        if !arena.bind_creature_parent(child, parent) {
            return Err(format!("Alliance Dragon {slot} lost its parent binding"));
        }
    }
    Ok(true)
}

/// sub_1ED30 blinks and consumes Alliance time during the ordinary attack
/// callback, then rejects the parent and targets other than its selection.
fn alliance_attack_target_allowed(
    arena: &mut SourceArena,
    slot: u16,
    target_slot: u16,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<bool, String> {
    let index = arena.objects.authored_dragons.iter().position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Dragon {slot} lost its attack sidecar"))?;
    let mut state = arena.objects.authored_dragons[index];
    if state.stage_var2 != 14 { return Ok(true); }
    let phase = arena.objects.authored_class5.iter().find(|row|
        row.active && row.source_entity_index == slot && row.model == DRAGON_MODEL)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its attack source"))?.source_byte_3e;
    let flags = super::super::firefly::alliance_blink_bits(
        state.stage_remaining.cast_unsigned(), state.alliance_duration, phase, false,
    );
    super::super::firefly::alliance_blink_children(arena, slot, flags, context)?;
    state.control_flags = (state.control_flags & !0x0600_0000) | flags;
    state.stage_remaining = state.stage_remaining.wrapping_sub(1);
    arena.objects.authored_dragons[index] = state;
    if state.stage_remaining <= 0 { return Ok(false); }
    if state.parent_entity_index == 0 { return Ok(true); }
    let Some(parent) = crate::native_world::source_target::read(arena, context, state.parent_entity_index)?
        else { return Ok(true); };
    if target_slot == state.parent_entity_index { return Ok(false); }
    let selected = parent.relations.target.ok_or_else(|| format!("Alliance Dragon parent {} has no target", state.parent_entity_index))?;
    let selected = if selected != 0 { selected } else {
        parent.relations.attacker.ok_or_else(|| format!("Alliance Dragon parent {} has no attacker", state.parent_entity_index))?
    };
    Ok(selected == 0 || selected == target_slot)
}

// Test-only observations at the actual producer and callback boundaries.
// A child allocated above the boss's slot may execute before the outer turn
// returns, so its initial mode need not be visible in an outer snapshot.
#[cfg(test)]
#[derive(Debug)]
pub(super) enum BossDragonReceipt {
    Born { child: SourceEntityHandle, parent: SourceEntityHandle, stage: u8, parts: Vec<SourceEntityHandle> },
    Follow(SourceEntityHandle),
    NoTarget { child: SourceEntityHandle, class3: Vec<u16>, before: i16, after: i16, living: bool },
    Expired { child: SourceEntityHandle, effect: Option<SourceEntityHandle>, hidden: bool,
        parent_live: bool, countdown: i16 },
}

#[cfg(test)]
thread_local! {
    pub(super) static BOSS_DRAGON_RECEIPTS: std::cell::RefCell<Option<Vec<BossDragonReceipt>>> =
        const { std::cell::RefCell::new(None) };
}

/// Construct the boss's real Dragon and its sixteen body segments, then apply
/// the post-constructor launch fields from `sub_21AB0`.
pub(crate) fn allocate_boss_summoned(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    position: Position,
    parent: SourceEntityHandle,
    owner_id: u16,
    target_slot: u16,
    yaw: i16,
) -> std::result::Result<Option<SourceEntityHandle>, String> {
    if arena.resolve(parent).is_none() {
        return Err("boss Dragon parent generation is no longer live".to_owned());
    }
    let Some(source) =
        arena
            .objects
            .allocate_authored_dragon(u16::MAX, position, DRAGON_LIFE, terrain)
    else {
        return Ok(None);
    };
    let slot = source.source_entity_index;
    // The boss constructs at its elevated launch point, not at terrain
    // height. Apply it to the root and copied body rows before publication.
    if let Some(root) = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
    {
        root.position = position;
    }
    // Follow the new constructor's linked head, not all rows carrying this
    // numeric root address: an earlier generation's tail can still be live
    // when the root address is reused.
    let mut next = arena.objects.authored_class5_runtime.iter()
        .find(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon constructor lost runtime {slot}"))?
        .linked_head;
    let mut occupied = Vec::new();
    while next != 0 {
        if occupied.len() >= DRAGON_PART_COUNT {
            return Err(format!("boss Dragon {slot} has an invalid part chain"));
        }
        let part = arena.objects.authored_dragon_parts.iter_mut()
            .find(|part| part.active && part.source_entity_index == next)
            .ok_or_else(|| format!("boss Dragon {slot} lost part {next}"))?;
        part.position = position;
        occupied.push((part.source_entity_index, position));
        next = part.next_entity_index;
    }
    // The economy constructor owns the real slots and map chains. Publish
    // those same occupants into the shared terrain map and clear any stale
    // raw packet left at a reused address.
    #[cfg(test)]
    let born_parts = occupied.iter().filter_map(|(slot, _)| arena.handle(*slot)).collect();
    occupied.push((slot, position));
    for (occupied_slot, occupied_position) in occupied {
        arena.entities[usize::from(occupied_slot)].reclaim_source_row();
        crate::world::effects::sync_position(
            arena,
            terrain,
            occupied_slot,
            occupied_position,
            true,
            false,
        )?;
    }
    let handle = arena
        .handle(slot)
        .ok_or_else(|| format!("boss Dragon constructor lost source slot {slot}"))?;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.active && row.source_entity_index == slot && row.model == DRAGON_MODEL)
        .ok_or_else(|| format!("boss Dragon constructor lost typed root {slot}"))?;
    source.action = DRAGON_STAGE_ACTION;
    source.word_0x96_150 = target_slot;
    source.actual_speed = 320;
    source.yaw = yaw;
    source.roll = yaw;
    let state = arena
        .objects
        .authored_dragons
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon constructor lost runtime sidecar {slot}"))?;
    state.stage_var2 = 17;
    state.parent_entity_index = parent.source_slot;
    state.parent_generation = parent.generation;
    state.stage_remaining = 250;
    state.entity_id = owner_id;
    if !arena.bind_dynamic_creature_origin(
        handle,
        crate::level_definition::CreatureKind::Dragon,
        CreatureRootOrigin::CreatureConversion {
            producer_slot: parent.source_slot,
        },
    ) {
        return Err(format!(
            "boss Dragon {slot} lost its generation-bound origin"
        ));
    }
    if !arena.bind_carried_creature_parent(handle, parent) {
        return Err(format!("boss Dragon {slot} lost its parent generation binding"));
    }
    #[cfg(test)]
    BOSS_DRAGON_RECEIPTS.with(|receipts| {
        if let Some(receipts) = receipts.borrow_mut().as_mut() {
            let stage = arena.objects.authored_dragons.iter()
                .find(|row| row.source_entity_index == slot)
                .expect("new boss Dragon stage").stage_var2;
            receipts.push(BossDragonReceipt::Born { child: handle, parent, stage, parts: born_parts });
        }
    });
    Ok(Some(handle))
}

#[derive(Default)]
pub(crate) struct DragonBossStageStep {
    pub(crate) retained_for_epilogue: bool,
    pub(crate) spell_feedback: Option<(u16, u8)>,
}

#[derive(Default)]
pub(crate) struct DragonAllianceStep {
    pub(crate) retained_for_epilogue: bool,
    pub(crate) spell_feedback: Vec<(u16, u8)>,
}

/// Source sub_1D5D0 -> sub_1E9C0 followed by sub_1F300's
/// projectile-dodge and vertical tails, against the same typed Dragon root.
pub(crate) fn step_alliance_stage_slot(
    arena: &mut SourceArena,
    slot: u16,
    frozen_model0_slots: &[u16],
    projectiles: &[DragonProjectileThreat],
    terrain: &mut SessionTerrain,
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<DragonAllianceStep, String> {
    let source_index = arena.objects.authored_class5.iter().position(|row|
        row.active && row.source_entity_index == slot && row.model == DRAGON_MODEL
            && row.action == DRAGON_STAGE_ACTION)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its stage source"))?;
    let state_index = arena.objects.authored_dragons.iter().position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its sidecar"))?;
    let runtime_index = arena.objects.authored_class5_runtime.iter().position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("Alliance Dragon {slot} lost its class5 runtime"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_dragons[state_index];
    let mut runtime = arena.objects.authored_class5_runtime[runtime_index];
    if state.stage_var2 != 14 { return Err(format!("Dragon {slot} is not in Alliance stage14")); }
    state.stage_remaining = state.stage_remaining.wrapping_sub(1);
    if state.stage_remaining > 0 {
        let flags = super::super::firefly::alliance_blink_bits(
            state.stage_remaining.cast_unsigned(), state.alliance_duration, source.source_byte_3e, false,
        );
        state.control_flags = (state.control_flags & !0x0600_0000) | flags;
        super::super::firefly::alliance_blink_children(arena, slot, flags, context)?;
    }
    let parent = if state.stage_remaining > 0 && state.parent_entity_index != 0 {
        crate::native_world::source_target::read(arena, context, state.parent_entity_index)?
            .filter(|row| row.life > 0)
    } else { None };
    let mut feedback = Vec::new();
    if let Some(parent) = parent {
        let saved_target = source.word_0x96_150;
        source.word_0x96_150 = state.parent_entity_index;
        let mut damaged = false;
        if source.pending_word_0x62 != 0 {
            source.life = source.life.wrapping_sub(runtime.pending_damage);
            source.word_0x26 = source.pending_word_0x62;
            source.pending_word_0x62 = 0;
            runtime.pending_damage = 0;
            damaged = true;
        } else { source.word_0x26 = 0; }
        let mut child = runtime.linked_head;
        let mut remaining = arena.entities.len();
        while child != 0 {
            if remaining == 0 { return Err(format!("Alliance Dragon {slot} has a cyclic child chain")); }
            remaining -= 1;
            let Some(view) = crate::native_world::source_target::read(arena, context, child)? else { break; };
            if view.life < source.life {
                source.life = view.life;
                source.word_0x26 = view.relations.attacker.ok_or_else(|| format!("Alliance Dragon child {child} has no attacker"))?;
                damaged = true;
                break;
            }
            child = view.relations.next.ok_or_else(|| format!("Alliance Dragon child {child} has no next link"))?;
        }
        if source.life < 0 {
            source.word_0x24 = source.word_0x26;
            state.stage_remaining = 1;
        } else {
            if step_dragon_motion(&mut source, &mut state, terrain) {
                arena.objects.decrement_source_creature_population();
            }
            if damaged {
                let attacker = source.word_0x26;
                let same_family = crate::native_world::source_target::read(arena, context, attacker)?
                    .is_some_and(|row| (row.class, row.model) == (5, DRAGON_MODEL));
                if attacker != state.parent_entity_index && !same_family {
                    source.word_0x96_150 = attacker;
                    source.action = DRAGON_ATTACK_ACTION;
                    feedback.push((state.parent_entity_index, 19));
                }
            } else if source.source_byte_3e & 7 == 0 {
                if !state.movement_blocked {
                    source.roll = i16::try_from(crate::heading_for_positions(source.position, parent.position))
                        .expect("Alliance Dragon parent heading fits i16");
                    if source.source_byte_3e & 0x3f == 0 { apply_dragon_wander(&mut source); }
                }
                if let Some(peer) = frozen_model0_slots.iter().find_map(|peer_slot| {
                    arena.objects.authored_class5.iter().find(|peer| {
                        peer.active && peer.model == DRAGON_MODEL && peer.source_entity_index == *peer_slot
                            && arena.objects.authored_dragons.iter().any(|other|
                                other.source_entity_index == *peer_slot && other.entity_id != state.entity_id)
                            && dragon_axes_within(source.position, peer.position, source.shift_rot_x)
                    })
                }) {
                    source.roll = i16::try_from(crate::heading_for_positions(peer.position, source.position))
                        .expect("Alliance Dragon separation heading fits i16");
                }
            }
        }
        let parent_target = parent.relations.target.ok_or_else(|| format!("Alliance Dragon parent {} has no target", state.parent_entity_index))?;
        let inherited = if parent_target != 0 { parent_target } else {
            parent.relations.attacker.ok_or_else(|| format!("Alliance Dragon parent {} has no attacker", state.parent_entity_index))?
        };
        source.word_0x96_150 = if inherited != 0 { inherited } else { saved_target };
        if source.word_0x96_150 != 0 {
            if let Some(target) = crate::native_world::source_target::read(arena, context, source.word_0x96_150)? {
                let allied = target.relations.parent == Some(state.parent_entity_index)
                    && target.relations.stage_mode == Some(14);
                if allied || target.life <= 0 || target.drawing_disabled() {
                    source.word_0x96_150 = 0;
                } else if distance_3d_wrapped(source.position, target.position) < u32::from(DRAGON_RANGE) {
                    source.action = DRAGON_ATTACK_ACTION;
                    feedback.push((state.parent_entity_index, 24));
                }
            }
        }
    } else {
        super::super::firefly::alliance_blink_children(arena, slot, 0, context)?;
        state.stage_var2 = 10;
        state.stage_var1 = state.stage_relation as u8;
        state.parent_entity_index = 0;
        state.parent_generation = 0;
        state.control_flags &= !0x0600_0000;
        source.word_0x96_150 = 0;
    }
    step_dragon_tails(&mut source, &mut state, terrain, &arena.objects.map_chains, projectiles);
    arena.objects.source_rng.insert(slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_dragons[state_index] = state;
    arena.objects.authored_class5_runtime[runtime_index] = runtime;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, source.active, false)?;
    Ok(DragonAllianceStep { retained_for_epilogue: true, spell_feedback: feedback })
}

/// Action7 for the boss-launched Dragon. Source1E580 reads the current parent
/// address; the original generation binding remains separate provenance.
pub(crate) fn step_boss_stage_slot(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    slot: u16,
    players: &[GoatPlayerTarget],
    class3_slots: &[u16],
    frozen_model0_slots: &[u16],
    projectiles: &[DragonProjectileThreat],
    target_context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<DragonBossStageStep, String> {
    let Some(source_index) = arena.objects.authored_class5.iter().position(|row| {
        row.active
            && row.drawing_enabled
            && row.source_entity_index == slot
            && row.model == DRAGON_MODEL
            && row.action == DRAGON_STAGE_ACTION
    }) else {
        return Ok(DragonBossStageStep::default());
    };
    let state_index = arena
        .objects
        .authored_dragons
        .iter()
        .position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon {slot} has no sidecar"))?;
    let runtime_index = arena
        .objects
        .authored_class5_runtime
        .iter()
        .position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon {slot} has no class-5 runtime"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_dragons[state_index];
    let mut runtime = arena.objects.authored_class5_runtime[runtime_index];
    #[cfg(test)]
    let entered_stage = state.stage_var2;
    #[cfg(test)]
    let mut expired = false;
    #[cfg(test)]
    let mut expiry_effect = None;
    #[cfg(test)]
    let mut expiry_parent = (false, 0);
    let entered_handle = arena
        .handle(slot)
        .ok_or_else(|| format!("boss Dragon {slot} lost its source generation"))?;
    if !matches!(state.stage_var2, 16 | 17) {
        return Err(format!(
            "boss Dragon {slot} has unsupported stage {}",
            state.stage_var2
        ));
    }
    let target_position = |slot: u16, arena: &SourceArena, allow_zero: bool| -> std::result::Result<Option<Position>, String> {
        let Some(row) = crate::native_world::source_target::read(arena, target_context, slot)? else {
            return Ok(None);
        };
        Ok((slot != 0
            && row.active
            && (row.life > 0 || allow_zero && row.life == 0)
            && !row.drawing_disabled())
        .then(|| {
            players
                .iter()
                .find(|player| player.entity_index == slot)
                .map_or(row.position, |player| player.position)
        }))
    };
    let mut spell_feedback = None;
    if state.stage_var2 == 17 {
        if step_dragon_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }
        if source.life < 0 {
            source.drawing_enabled = false;
        } else if let Some(target) = target_position(source.word_0x96_150, arena, true)? {
            source.roll = i16::try_from(crate::heading_for_positions(source.position, target))
                .expect("Dragon launch heading fits i16");
            source.actual_speed = source.actual_speed.wrapping_sub(8);
            if source.actual_speed <= 16 {
                source.actual_speed = DRAGON_ACTUAL_SPEED;
                state.stage_var2 = 16;
            }
        } else {
            state.stage_var2 = 16;
        }
    } else {
        let parent_slot = state.parent_entity_index;
        let parent_position = if parent_slot != 0 {
            crate::native_world::source_target::read(arena, target_context, parent_slot)?
                .filter(|parent| parent.life >= 0 && !parent.drawing_disabled())
                .map(|parent| parent.position)
        } else {
            None
        };
        #[cfg(test)]
        { expiry_parent = (parent_position.is_some(), state.stage_remaining); }
        if parent_position.is_none() {
            state.stage_remaining = 0;
        }
        if state.stage_remaining <= 0 {
            #[cfg(test)]
            { expired = source.life >= 0; }
            let effect = crate::world::effects::allocate(
                arena,
                terrain,
                sim_definition::adapter::mc2_effect_definition(
                    crate::level_definition::EffectKind::Impact,
                ),
                source.position,
                particles,
            )?;
            #[cfg(test)]
            {
                if expired {
                    expiry_effect = effect.map(|slot| {
                        let row = &arena.entities()[usize::from(slot)];
                        assert_eq!((row.class, row.model), (10, 0), "expiry must allocate the actual Impact carrier");
                        arena.handle(slot).expect("new expiry effect generation")
                    });
                }
            }
            #[cfg(not(test))]
            let _ = effect;
            if arena.resolve(entered_handle).is_none() {
                return Ok(DragonBossStageStep::default());
            }
            source.drawing_enabled = false;
        } else {
            let parent_position =
                parent_position.expect("positive remaining lifetime has a live parent");
            let mut target = target_position(source.word_0x96_150, arena, false)?;
            if target.is_none() {
                source.word_0x96_150 = 0;
                if source.source_byte_3e & 7 == 0 {
                    let parent_owner = crate::native_world::source_target::read(arena, target_context, parent_slot)?
                        .ok_or_else(|| format!("boss Dragon {slot} lost its parent during target scan"))?.source_id;
                    let mut best = u32::MAX;
                    for candidate in class3_slots.iter().copied() {
                        let Some(row) = crate::native_world::source_target::read(arena, target_context, candidate)? else {
                            continue;
                        };
                        if row.class != 3
                            || !matches!(row.model, 0 | 1)
                            || row.source_id == parent_owner
                        {
                            continue;
                        }
                        let position = players.iter().find(|player| player.entity_index == candidate)
                            .map_or(row.position, |player| player.position);
                        let distance = crate::legacy_sqrt(squared_wrapping_xy_distance(
                            parent_position,
                            position,
                        ));
                        if distance < best {
                            best = distance;
                            source.word_0x96_150 = candidate;
                            target = Some(position);
                        }
                    }
                }
            }
            let mut damaged = false;
            if source.pending_word_0x62 != 0 {
                source.life = source.life.wrapping_sub(runtime.pending_damage);
                source.word_0x26 = source.pending_word_0x62;
                source.pending_word_0x62 = 0;
                runtime.pending_damage = 0;
                damaged = true;
            } else {
                source.word_0x26 = 0;
            }
            let mut child_slot = runtime.linked_head;
            while child_slot != 0 {
                let Some(child) = arena
                    .objects
                    .authored_dragon_parts
                    .iter()
                    .find(|row| row.source_entity_index == child_slot)
                else {
                    break;
                };
                if child.life < source.life {
                    source.life = child.life;
                    source.word_0x26 = child.word_0x26;
                    damaged = true;
                    break;
                }
                child_slot = child.next_entity_index;
            }
            if source.life < 0 {
                // sub_1E700 leaves the StageVar callback active and makes
                // the remaining lifetime one instead of entering pre-kill.
                source.word_0x24 = source.word_0x26;
                source.action = DRAGON_STAGE_ACTION;
                state.stage_remaining = 1;
            } else if damaged {
                if step_dragon_motion(&mut source, &mut state, terrain) {
                    arena.objects.decrement_source_creature_population();
                }
                let attacker = source.word_0x26;
                let same_family = arena.objects.authored_class5.iter().any(|row| {
                    row.active && row.source_entity_index == attacker && row.model == DRAGON_MODEL
                }) || arena.objects.authored_dragon_parts.iter().any(|part| {
                    part.active
                        && part.source_entity_index == attacker
                        && part.model == DRAGON_MODEL
                });
                if attacker == parent_slot || same_family {
                    source.action = DRAGON_STAGE_ACTION;
                } else {
                    source.word_0x96_150 = attacker;
                    source.action = DRAGON_ATTACK_ACTION;
                    spell_feedback = Some((parent_slot, 19));
                }
            } else {
                if step_dragon_motion(&mut source, &mut state, terrain) {
                    arena.objects.decrement_source_creature_population();
                }
                if source.source_byte_3e & 7 == 0 {
                    if !state.movement_blocked {
                        source.roll = i16::try_from(crate::heading_for_positions(
                            source.position,
                            target.unwrap_or(parent_position),
                        ))
                        .expect("Dragon stage heading fits i16");
                        if source.source_byte_3e & 0x3f == 0 {
                            apply_dragon_wander(&mut source);
                        }
                    }
                    let entity_id = state.entity_id;
                    if let Some(peer) = frozen_model0_slots.iter().find_map(|peer_slot| {
                        arena.objects.authored_class5.iter().find(|peer| {
                            peer.active
                                && peer.model == DRAGON_MODEL
                                && peer.source_entity_index == *peer_slot
                                && arena.objects.authored_dragons.iter().any(|other| {
                                    other.source_entity_index == *peer_slot && other.entity_id != entity_id
                                })
                                && dragon_axes_within(source.position, peer.position, source.shift_rot_x)
                        })
                    }) {
                        source.roll = i16::try_from(crate::heading_for_positions(
                            peer.position,
                            source.position,
                        ))
                        .expect("Dragon separation heading fits i16");
                    }
                }
            }
            if let Some(target) = target {
                if source.source_byte_3e & 7 == 0
                    && distance_3d_wrapped(source.position, target) < u32::from(DRAGON_RANGE)
                {
                    source.action = DRAGON_ATTACK_ACTION;
                }
            } else {
                source.word_0x96_150 = 0;
                #[cfg(test)]
                let before = state.stage_remaining;
                state.stage_remaining = state.stage_remaining.wrapping_sub(4);
                #[cfg(test)]
                BOSS_DRAGON_RECEIPTS.with(|receipts| {
                    if let Some(receipts) = receipts.borrow_mut().as_mut() {
                        receipts.push(BossDragonReceipt::NoTarget { child: entered_handle,
                            class3: class3_slots.to_vec(), before, after: state.stage_remaining,
                            living: source.life >= 0 });
                    }
                });
            }
        }
    }
    if state.stage_var2 == 16 {
        step_dragon_font_counter(
            &mut source,
            &mut state,
            &arena.objects.map_chains,
            projectiles,
        );
    }
    step_dragon_vertical(&mut source, terrain);
    // An expiry effect can evict a different typed slot, shifting the
    // backing vectors even when this Dragon generation survives.
    let source_index = arena
        .objects
        .authored_class5
        .iter()
        .position(|row| row.active && row.source_entity_index == slot && row.model == DRAGON_MODEL)
        .ok_or_else(|| format!("boss Dragon {slot} lost its root during callback"))?;
    let state_index = arena
        .objects
        .authored_dragons
        .iter()
        .position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon {slot} lost its sidecar during callback"))?;
    let runtime_index = arena
        .objects
        .authored_class5_runtime
        .iter()
        .position(|row| row.source_entity_index == slot)
        .ok_or_else(|| format!("boss Dragon {slot} lost its runtime during callback"))?;
    arena.objects.source_rng.insert(slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_dragons[state_index] = state;
    arena.objects.authored_class5_runtime[runtime_index] = runtime;
    crate::world::effects::sync_position(
        arena,
        terrain,
        slot,
        source.position,
        source.active,
        false,
    )?;
    #[cfg(test)]
    BOSS_DRAGON_RECEIPTS.with(|receipts| {
        if let Some(receipts) = receipts.borrow_mut().as_mut() {
            if entered_stage == 17 && state.stage_var2 == 16 {
                receipts.push(BossDragonReceipt::Follow(entered_handle));
            }
            if expired {
                receipts.push(BossDragonReceipt::Expired { child: entered_handle,
                    effect: expiry_effect, hidden: !source.drawing_enabled,
                    parent_live: expiry_parent.0, countdown: expiry_parent.1 });
            }
        }
    });
    Ok(DragonBossStageStep { retained_for_epilogue: true, spell_feedback })
}

/// Publish the final fixed-address bytes before the source boundary releases
/// hidden typed roots and bodies. Later body callbacks may still read a
/// reclaimed predecessor's position and yaw even though its class is zero.
pub(crate) fn prepare_retiring_dragon_rows(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
) -> std::result::Result<(), String> {
    let roots = arena
        .objects
        .authored_class5
        .iter()
        .filter(|source| {
            source.active
                && source.model == DRAGON_MODEL
                && !source.drawing_enabled
                && (source.action == DRAGON_KILL_ACTION || arena.objects.authored_dragons.iter().any(|state| {
                    state.source_entity_index == source.source_entity_index
                        && matches!(state.stage_var2, 16 | 17)
                }))
        })
        .copied()
        .collect::<Vec<_>>();
    let parts = arena
        .objects
        .authored_dragon_parts
        .iter()
        .filter(|part| part.active && !part.drawing_enabled)
        .copied()
        .collect::<Vec<_>>();
    for source in roots {
        let slot = source.source_entity_index;
        let flags = arena
            .objects
            .authored_dragons
            .iter()
            .find(|state| state.source_entity_index == slot)
            .map_or(0, |state| state.control_flags)
            | 0x400;
        let entity_id = arena.objects.authored_dragons.iter()
            .find(|state| state.source_entity_index == slot)
            .map_or(slot, |state| state.entity_id);
        let owner = arena.objects.source_owner(slot);
        crate::world::effects::sync_position(arena, terrain, slot, source.position, false, false)?;
        let row = arena
            .entities
            .get_mut(usize::from(slot))
            .ok_or_else(|| format!("retiring Dragon root {slot} is outside the source arena"))?;
        row.reclaim_source_row();
        row.model = source.model;
        row.record[68] = source.model;
        row.source_id = entity_id;
        row.record[30..32].copy_from_slice(&entity_id.to_le_bytes());
        row.set_source_player_entity_index(owner);
        row.set_source_action(source.action);
        row.set_position(source.position);
        row.set_yaw(source.yaw);
        row.pitch = source.pitch;
        row.record[34..36].copy_from_slice(&source.pitch.to_le_bytes());
        row.set_source_roll(source.roll);
        row.set_fov(source.fov);
        row.set_life(source.life);
        row.set_max_life(source.max_life);
        row.set_mana(source.mana);
        row.set_subspell_index(source.subspell_index);
        row.set_entity_rng(source.entity_rng);
        row.set_control_flags(flags);
        row.set_phase(source.source_byte_3e);
    }
    for part in parts {
        let slot = part.source_entity_index;
        crate::world::effects::sync_position(arena, terrain, slot, part.position, false, false)?;
        let row = arena
            .entities
            .get_mut(usize::from(slot))
            .ok_or_else(|| format!("retiring Dragon part {slot} is outside the source arena"))?;
        row.reclaim_source_row();
        row.model = part.model;
        row.record[68] = part.model;
        row.source_id = part.entity_id;
        row.record[30..32].copy_from_slice(&part.entity_id.to_le_bytes());
        row.set_source_action(part.action);
        row.set_position(part.position);
        row.set_yaw(part.yaw);
        row.pitch = part.pitch;
        row.record[34..36].copy_from_slice(&part.pitch.to_le_bytes());
        row.set_source_roll(part.roll);
        row.set_fov(part.fov);
        row.set_life(part.life);
        row.set_max_life(part.max_life);
        row.set_mana(part.mana);
        row.set_subspell_index(part.subspell_index);
        row.set_entity_rng(part.entity_rng);
        row.set_control_flags(part.control_flags);
        row.set_phase(part.source_byte_3e);
        row.record[54..56].copy_from_slice(&part.previous_entity_index.to_le_bytes());
        row.record[56..58].copy_from_slice(&part.next_entity_index.to_le_bytes());
        row.record[58..60].copy_from_slice(&part.word_0x36.to_le_bytes());
        row.record[61] = part.source_byte_39;
    }
    Ok(())
}

pub(crate) fn retire_hidden_boss_dragons_at_source_boundary(arena: &mut SourceArena) {
    let hidden = arena
        .objects
        .authored_dragons
        .iter()
        .filter(|row| matches!(row.stage_var2, 16 | 17))
        .map(|row| row.source_entity_index)
        .collect::<std::collections::BTreeSet<_>>();
    for source in arena.objects.authored_class5.iter_mut().filter(|row| {
        row.active
            && row.model == DRAGON_MODEL
            && !row.drawing_enabled
            && (row.action == DRAGON_KILL_ACTION || hidden.contains(&row.source_entity_index))
    }) {
        source.active = false;
    }
    for part in arena
        .objects
        .authored_dragon_parts
        .iter_mut()
        .filter(|part| part.active && !part.drawing_enabled)
    {
        part.active = false;
    }
}

/// `sub_12500` restores the boss child's StageVar callback after an attack
/// returns to roaming; active attack/flee and death callbacks are untouched.
pub(crate) fn prepare_boss_stage_pass(arena: &mut SourceArena, frozen_model0_slots: &[u16]) {
    for slot in frozen_model0_slots {
        let Some(state) = arena
            .objects
            .authored_dragons
            .iter()
            .find(|state| state.source_entity_index == *slot)
        else {
            continue;
        };
        if !matches!(state.stage_var2, 14 | 16 | 17) {
            continue;
        }
        if let Some(source) = arena.objects.authored_class5.iter_mut().find(|source| {
            source.active
                && source.drawing_enabled
                && source.life >= 0
                && source.source_entity_index == *slot
                && source.model == DRAGON_MODEL
                && !matches!(source.action & 7, 2 | 4 | 5 | 6)
        }) {
            source.action = DRAGON_STAGE_ACTION;
        }
    }
}

/// After Alliance expires, source sub_12500 rebinds the saved StageVar on
/// the next source pass. Keep the shared route counter and thinning rules.
pub(crate) fn prepare_alliance_stage_pass(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    frozen_model0_slots: &[u16],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<(), String> {
    for &slot in frozen_model0_slots {
        let Some(source_index) = arena.objects.authored_class5.iter().position(|source|
            source.active && source.source_entity_index == slot && source.model == DRAGON_MODEL)
            else { continue; };
        let Some(state_index) = arena.objects.authored_dragons.iter().position(|state|
            state.source_entity_index == slot && matches!(state.stage_var2, 1 | 2 | 6 | 10))
            else { continue; };
        let mut source = arena.objects.authored_class5[source_index];
        let mut state = arena.objects.authored_dragons[state_index];
        let mut index = state.stage_var1 as i8;
        let mut mode = state.stage_var2 as i8;
        let mut error = None;
        crate::native_world::creatures::stage_route::Route {
            model: DRAGON_MODEL, position: source.position, action: &mut source.action,
            index: &mut index, mode: &mut mode, relation: &mut state.stage_relation,
        }.prepare(runtime, |target| match crate::native_world::source_target::read(arena, context, target) {
            Ok(Some(view)) => view.life < 0 || view.drawing_disabled(),
            Ok(None) => false,
            Err(e) => { error = Some(e); false }
        });
        if let Some(error) = error { return Err(error); }
        state.stage_var1 = index as u8;
        state.stage_var2 = mode as u8;
        arena.objects.authored_class5[source_index] = source;
        arena.objects.authored_dragons[state_index] = state;
    }
    Ok(())
}

/// sub_12100 binds a route only after the Dragon constructor succeeds.
pub(crate) fn bind_authored_stage_in_arena(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    slot: u16,
    stage_index: u8,
) -> std::result::Result<(), String> {
    let source_index = arena.objects.authored_class5.iter().position(|source|
        source.active && source.source_entity_index == slot && source.model == DRAGON_MODEL)
        .ok_or_else(|| format!("Dragon {slot} lost its stage source"))?;
    let state_index = arena.objects.authored_dragons.iter().position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Dragon {slot} lost its stage sidecar"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_dragons[state_index];
    let mut index = state.stage_var1 as i8;
    let mut mode = state.stage_var2 as i8;
    crate::native_world::creatures::stage_route::Route {
        model: DRAGON_MODEL, position: source.position, action: &mut source.action,
        index: &mut index, mode: &mut mode, relation: &mut state.stage_relation,
    }.bind(runtime, stage_index);
    state.stage_var1 = index as u8;
    state.stage_var2 = mode as u8;
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_dragons[state_index] = state;
    Ok(())
}

/// Dragon's source stage-1 patrol, stage-2 guard, and stage-6 wander.
/// sub_1F300 always executes the Dragon-specific tails after these callbacks.
pub(crate) fn step_authored_stage_in_arena(
    arena: &mut SourceArena,
    runtime: &RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    slot: u16,
    players: &[GoatPlayerTarget],
    frozen_model0_slots: &[u16],
    projectiles: &[DragonProjectileThreat],
    context: crate::native_world::source_target::Context<'_>,
) -> std::result::Result<DragonAllianceStep, String> {
    let source_index = arena.objects.authored_class5.iter().position(|source|
        source.active && source.source_entity_index == slot && source.model == DRAGON_MODEL
            && source.action == DRAGON_STAGE_ACTION)
        .ok_or_else(|| format!("Dragon {slot} lost its authored stage source"))?;
    let state_index = arena.objects.authored_dragons.iter().position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Dragon {slot} lost its authored stage sidecar"))?;
    let runtime_index = arena.objects.authored_class5_runtime.iter().position(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("Dragon {slot} lost its creature runtime"))?;
    let mut source = arena.objects.authored_class5[source_index];
    let mut state = arena.objects.authored_dragons[state_index];
    let mut creature = arena.objects.authored_class5_runtime[runtime_index];
    if !matches!(state.stage_var2, 1 | 2 | 6) {
        return Err(format!("Dragon {slot} has unsupported authored stage {}", state.stage_var2));
    }
    let point = if matches!(state.stage_var2, 1 | 2) {
        let stage = runtime.stage_variables.get(usize::from(state.stage_var1))
            .ok_or_else(|| format!("Dragon {slot} lost StageVar {}", state.stage_var1))?;
        let RuntimeRelation::AxisScalar(point) = stage.relation else {
            return Err(format!("Dragon {slot} stage has no point"));
        };
        Position { x: point as u16, y: (point >> 16) as u16, z: 0 }
    } else { Position::default() };
    let guard = state.stage_var2 == 2
        && (i32::from(point.x.cast_signed()) - i32::from(source.position.x.cast_signed())).abs() <= 3072
        && (i32::from(point.y.cast_signed()) - i32::from(source.position.y.cast_signed())).abs() <= 3072;
    let wander = state.stage_var2 == 6 || guard;
    let saved_target = source.word_0x96_150;
    if consume_dragon_damage(&mut source, &mut creature, &arena.objects.authored_dragon_parts, terrain) {
        if source.life >= 0 {
            let same_family = crate::native_world::source_target::read(arena, context, source.word_0x26)?
                .is_some_and(|row| (row.class, row.model) == (5, DRAGON_MODEL));
            if same_family {
                source.word_0x96_150 = saved_target;
                source.action = DRAGON_STAGE_ACTION;
            } else {
                state.stage_var2 = 10;
            }
        }
    } else {
        if step_dragon_motion(&mut source, &mut state, terrain) {
            arena.objects.decrement_source_creature_population();
        }
        if wander {
            // Owner descriptor71 byte32 has bit2 clear, so sub_1E1C0 moves
            // and draws its guarded random turn every sixteen visits.
            if source.source_byte_3e & 15 == 0 && !state.movement_blocked {
                source.entity_rng = next_rng16(source.entity_rng);
                source.roll = source.roll.wrapping_add(
                    i16::try_from(source.entity_rng % 113 + 142).expect("Dragon wander turn fits i16")
                ) & 0x07ff;
            }
        } else if source.source_byte_3e & 7 == 0 {
            if !state.movement_blocked {
                source.roll = i16::try_from(crate::heading_for_positions(source.position, point))
                    .expect("Dragon stage heading fits i16");
                if source.source_byte_3e & 0x3f == 0 { apply_dragon_wander(&mut source); }
            }
            if let Some(peer) = frozen_model0_slots.iter().find_map(|peer_slot| {
                arena.objects.authored_class5.iter().find(|peer| {
                    peer.active && peer.model == DRAGON_MODEL && peer.source_entity_index == *peer_slot
                        && arena.objects.authored_dragons.iter().any(|other|
                            other.source_entity_index == *peer_slot && other.entity_id != state.entity_id)
                        && dragon_axes_within(source.position, peer.position, source.shift_rot_x)
                })
            }) {
                source.roll = i16::try_from(crate::heading_for_positions(peer.position, source.position))
                    .expect("Dragon stage separation heading fits i16");
            }
        }
    }
    if state.stage_var2 == 2 && source.action == DRAGON_STAGE_ACTION && source.source_byte_39 != 0
        && source.source_byte_3e % DRAGON_DESCRIPTOR_CADENCE == 0
    {
        let range_squared = u32::from(DRAGON_RANGE).pow(2);
        if let Some(target) = players.iter().filter(|target| target.control_flags & 0x20 == 0)
            .filter_map(|target| {
                let dx = i32::from(target.position.x) - i32::from(source.position.x);
                let dy = i32::from(target.position.y.wrapping_sub(source.position.y).cast_signed());
                let distance = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)).cast_unsigned();
                let heading = crate::heading_for_positions(source.position, target.position);
                (distance <= range_squared && crate::angle_distance(i32::from(source.yaw), heading) < DRAGON_VIEW_HALF_ANGLE)
                    .then_some((distance, target.entity_index))
            }).min_by_key(|(distance, _)| *distance).map(|(_, slot)| slot)
        {
            source.word_0x96_150 = target;
            state.stage_var2 = 10;
            source.action = DRAGON_ATTACK_ACTION;
        }
    }
    step_dragon_tails(&mut source, &mut state, terrain, &arena.objects.map_chains, projectiles);
    arena.objects.source_rng.insert(slot, source.entity_rng);
    arena.objects.authored_class5[source_index] = source;
    arena.objects.authored_dragons[state_index] = state;
    arena.objects.authored_class5_runtime[runtime_index] = creature;
    crate::world::effects::sync_position(arena, terrain, slot, source.position, source.active, false)?;
    Ok(DragonAllianceStep { retained_for_epilogue: true, spell_feedback: Vec::new() })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct DragonAttackStep {
    pub(crate) live: bool,
    pub(crate) fireball: Option<DragonFireballLaunch>,
}

/// Run the post-1CC20 Dragon tails against the current arena occupant, after
/// allocation and target feedback, rather than against a preallocation copy.
pub(crate) fn finish_attack_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    source_slot: u16,
    projectiles: &[DragonProjectileThreat],
) -> std::result::Result<bool, String> {
    let handle = arena.handle(source_slot)
        .ok_or_else(|| format!("Dragon attack tail {source_slot} lost its current address"))?;
    if !matches!(arena.resolve(handle), Some(crate::campaign::source_arena::SourceEntityView::Dynamic(
        ArenaObjectKind::AuthoredClass5
    ))) {
        return Err(format!("Dragon attack tail {source_slot} is no longer a typed class5 carrier"));
    }
    let live = arena.objects.finish_authored_dragon_attack_slot(source_slot, terrain, projectiles)?;
    if live {
        let position = arena.objects.authored_class5.iter()
            .find(|source| source.active && source.source_entity_index == source_slot && source.model == DRAGON_MODEL)
            .ok_or_else(|| format!("Dragon attack tail {source_slot} lost its typed source"))?.position;
        crate::world::effects::sync_position(arena, terrain, source_slot, position, true, false)?;
    }
    Ok(live)
}

/// Complete sub_1CC20's real allocation and target feedback before its
/// Dragon-specific sound and subsequent action-2 tails. NewEvent may replace
/// either fixed address, so feedback resolves the current target afterward.
pub(crate) fn produce_attack_fireball(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    context: crate::native_world::source_target::Context<'_>,
    source_slot: u16,
    launch: DragonFireballLaunch,
) -> std::result::Result<Option<FlightEvent>, String> {
    let spawned = crate::native_world::guided_projectile::boss::construct_creature_fireball(
        arena, terrain, particles, context, source_slot, launch.target_entity_index,
        FireballProjectileOrigin::Dragon, launch.payload,
    )?;
    if spawned.is_none() {
        return Ok(None);
    }
    if crate::native_world::source_target::read(arena, context, launch.target_entity_index)?
        .is_some_and(|target| (target.class, target.model) == (3, 0))
    {
        let _ = WorldObjectState::apply_creature_fireball_target_feedback(
            &mut arena.entities, launch.target_entity_index,
        );
    }
    mark_source_audio_call(SourceAudioCallTag::DragonAction02Fireball);
    Ok(Some(FlightEvent::PrepareSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite::DragonFireball,
        entity_index: source_slot,
        player_index: -1,
        sound_id: MC2_DRAGON_ASSETS.attack_sound,
    }))
}

fn kill_current_dragon(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    slot: u16,
    is_part: bool,
) -> std::result::Result<(), String> {
    let original = arena.handle(slot)
        .ok_or_else(|| format!("Dragon death lost source handle at {slot}"))?;
    let (position, yaw, mana, rng) = if is_part {
        let part = arena.objects.authored_dragon_parts.iter()
            .find(|part| part.active && part.source_entity_index == slot)
            .ok_or_else(|| format!("Dragon death lost part at {slot}"))?;
        (part.position, part.yaw, part.mana, part.entity_rng)
    } else {
        let root = arena.objects.authored_class5.iter()
            .find(|root| root.active && root.source_entity_index == slot && root.model == DRAGON_MODEL)
            .ok_or_else(|| format!("Dragon death lost root at {slot}"))?;
        (root.position, root.yaw, root.mana, root.entity_rng)
    };
    let mut rng = rng;
    let death = portable::prepare_death(position, yaw, mana, &mut rng);
    let (position, yaw, mana) = (death.position, death.yaw, death.mana);
    if mana > 0 {
        if is_part {
            arena.objects.authored_dragon_parts.iter_mut()
                .find(|part| part.active && part.source_entity_index == slot)
                .expect("the part was read above").entity_rng = rng;
        } else {
            arena.objects.authored_class5.iter_mut()
                .find(|root| root.active && root.source_entity_index == slot)
                .expect("the root was read above").entity_rng = rng;
        }
        arena.objects.source_rng.insert(slot, rng);
        let owner = arena.objects.source_owner(slot);
        crate::world::effects::spawn_death_mana_sphere(
            arena, terrain, slot, position, yaw, mana, owner,
        )?;
        crate::world::effects::clear_replacement_mana_owner(arena, slot)?;
        arena.objects.source_owner.insert(slot, 0);
    }
    let current = crate::native_world::source_target::read(
        arena, crate::native_world::source_target::Context::default(), slot,
    )?.ok_or_else(|| format!("Dragon death lost current source address {slot}"))?;
    let burst = if current.control_flags & 0x10_0000 == 0 {
        crate::world::effects::spawn_death_burst(
            arena, terrain, particles, slot, current.position, current.source_id,
        )?
    } else { None };
    if !crate::world::effects::hide_birth_replacement(arena, slot, burst)? {
        if arena.resolve(original).is_none() {
            return Err(format!("Dragon death cannot hide replacement at source slot {slot}"));
        }
        if is_part {
            let part = arena.objects.authored_dragon_parts.iter_mut()
                .find(|part| part.active && part.source_entity_index == slot)
                .ok_or_else(|| format!("Dragon death lost part at {slot}"))?;
            part.drawing_enabled = false;
            part.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        } else {
            arena.objects.authored_class5.iter_mut()
                .find(|root| root.active && root.source_entity_index == slot)
                .ok_or_else(|| format!("Dragon death lost root at {slot}"))?
                .drawing_enabled = false;
            arena.objects.authored_dragons.iter_mut()
                .find(|state| state.source_entity_index == slot)
                .ok_or_else(|| format!("Dragon death lost root state at {slot}"))?
                .control_flags |= ENTITY_DRAW_DISABLED_BIT;
        }
    }
    Ok(())
}

pub(crate) fn step_lifecycle_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    source_slot: u16,
) -> std::result::Result<DragonLifecycleStep, String> {
    let result = arena.objects.step_authored_dragon_lifecycle_slot(source_slot, terrain)?;
    if result.death_due { kill_current_dragon(arena, terrain, particles, source_slot, false)?; }
    Ok(result)
}

pub(crate) fn step_part_in_arena(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    source_slot: u16,
    targets: source_target::Context<'_>,
) -> std::result::Result<bool, String> {
    let Some(part) = arena.objects.authored_dragon_parts.iter().find(|part| {
        part.active && part.source_entity_index == source_slot && part.model == DRAGON_MODEL
    }).copied() else {
        return Ok(false);
    };
    // The generic action-5 callback does not follow the previous segment.
    // Earlier segments may already have changed into their death products.
    if part.action == DRAGON_KILL_ACTION {
        if part.source_byte_3e & 7 == 0 {
            kill_current_dragon(arena, terrain, particles, source_slot, true)?;
        }
        return Ok(true);
    }
    if part.action != DRAGON_PART_ACTION {
        return Ok(false);
    }
    let previous = part.previous_entity_index;
    let predecessor = if let Some(view) = source_target::read(arena, targets, previous)? {
        DragonPredecessor {
            class: view.class,
            position: view.position,
            yaw: view.yaw,
        }
    } else {
        let sentinel = arena.entities.get(usize::from(previous))
            .ok_or_else(|| format!("Dragon predecessor {previous} is outside the source arena"))?;
        DragonPredecessor {
            class: sentinel.class,
            position: sentinel.position,
            yaw: Some(sentinel.yaw),
        }
    };
    // sub_1B6B0 reads predecessor yaw only in the dormant, fourth-phase
    // branch. A different current carrier need not expose an unused yaw.
    if part.source_byte_39 == 0 && part.source_byte_3e & 3 == 0 && predecessor.yaw.is_none() {
        return Err(format!(
            "Dragon predecessor {previous} class{} has no current yaw on its stationary follow visit",
            predecessor.class
        ));
    }
    Ok(arena.objects.step_authored_dragon_part_slot(source_slot, terrain, predecessor))
}

impl WorldObjectState {
    /// Run the generic action-4/action-5 creature lifecycle for one Dragon
    /// root. `PreKillEntity_1C890` changes every linked body row to action 5
    /// before changing the root; `KillEntity_1C930` then converts each row's
    /// own mana on its independent byte-0x3E cadence.
    pub(crate) fn step_authored_dragon_lifecycle_slot(
        &mut self,
        source_slot: u16,
        _terrain: &SessionTerrain,
    ) -> std::result::Result<DragonLifecycleStep, String> {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
        }) else {
            return Ok(DragonLifecycleStep::default());
        };
        let runtime_index = self
            .authored_class5_runtime
            .iter()
            .position(|runtime| runtime.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no class-5 runtime"))?;
        let _dragon_index = self
            .authored_dragons
            .iter()
            .position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no runtime sidecar"))?;
        let mut source = self.authored_class5[source_index];

        let result = portable::lifecycle(
            &mut source,
            &self.authored_class5_runtime[runtime_index],
            &mut self.authored_dragon_parts,
        );
        self.authored_class5[source_index] = source;
        Ok(result)
    }

    /// Reproduce `sub_4B240`: one Dragon root followed by sixteen copied body
    /// rows, then map-link the root after the body chain. Source admission
    /// requires sixteen ordinary free slots, although root plus sixteen parts
    /// need seventeen allocations. NewEvent may replace an existing row for
    /// the last part; if it cannot, the fifteen-part chain remains live.
    pub(crate) fn allocate_authored_dragon(
        &mut self,
        authored_index: u16,
        mut position: Position,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if !(1..=i32::MAX).contains(&max_life) || self.free_slot_count() < DRAGON_PART_COUNT {
            return None;
        }
        let before = self.clone();
        position.z = terrain.ground_height(position);
        let source_entity_index = self.allocate_slot()?;
        let source_byte_3e = self.class5_model0_constructor_phase;
        self.class5_model0_constructor_phase = source_byte_3e.wrapping_add(1);
        let bindings = portable::DragonConstructionBindings {
            descriptor: MC2_DRAGON_ASSETS.descriptor,
            root_particle: MC2_DRAGON_ASSETS.root_particle,
            first_part_particle: MC2_DRAGON_ASSETS.first_part_particle,
        };
        let (mut source, mut creature_runtime, dragon_runtime) = portable::root(
            source_entity_index,
            authored_index,
            position,
            max_life,
            self.global_rng,
            source_byte_3e,
            bindings,
        );
        let entity_rng = source.entity_rng;

        let mut previous_entity_index = source_entity_index;
        let mut first_part = 0;
        for part_index in 0..DRAGON_PART_COUNT {
            let Some(part_slot) = self.allocate_slot() else {
                // With the source admission check only the final allocation
                // can fail; earlier successful rows and the root survive.
                debug_assert_eq!(part_index, DRAGON_PART_COUNT - 1);
                break;
            };
            if self
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: part_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .is_err()
            {
                *self = before;
                return None;
            }
            let part = portable::part(
                &mut source,
                part_slot,
                part_index,
                previous_entity_index,
                bindings,
            );
            if first_part == 0 {
                first_part = part_slot;
            }
            if previous_entity_index != source_entity_index
                && let Some(previous) = self
                    .authored_dragon_parts
                    .iter_mut()
                    .find(|previous| previous.source_entity_index == previous_entity_index)
            {
                previous.next_entity_index = part_slot;
            }
            self.source_rng.insert(part_slot, entity_rng);
            self.source_owner.insert(part_slot, 0);
            self.authored_dragon_parts.push(part);
            previous_entity_index = part_slot;
        }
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
            *self = before;
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.source_owner.insert(source_entity_index, 0);
        self.authored_class5.push(source);
        creature_runtime.linked_head = first_part;
        self.authored_class5_runtime.push(creature_runtime);
        self.authored_dragons.push(dragon_runtime);
        Some(source)
    }

    /// Run the undamaged `sub_1EF40` action-1 callback: ordinary creature
    /// motion/roam, the initially inert font tail, then Dragon vertical
    /// motion. Damage and successor actions remain visibly unsupported until
    /// their own package-reached callbacks are implemented.
    pub(crate) fn step_authored_dragon_roam_slot(
        &mut self,
        source_slot: u16,
        players: &[GoatPlayerTarget],
        frozen_model0_slots: &[u16],
        terrain: &SessionTerrain,
        projectiles: &[DragonProjectileThreat],
    ) -> std::result::Result<bool, String> {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
                && source.action == DRAGON_ROAM_ACTION
        }) else {
            return Ok(false);
        };
        let Some(state_index) = self
            .authored_dragons
            .iter()
            .position(|state| state.source_entity_index == source_slot)
        else {
            return Err(format!(
                "Dragon source slot {source_slot} has no runtime sidecar"
            ));
        };
        let runtime_index = self
            .authored_class5_runtime
            .iter()
            .position(|runtime| runtime.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no class-5 runtime"))?;

        let mut source = self.authored_class5[source_index];
        let mut state = self.authored_dragons[state_index];
        let mut runtime = self.authored_class5_runtime[runtime_index];
        let killed = portable::roam(
            &mut source,
            &mut runtime,
            &mut state,
            &self.authored_dragon_parts,
            players,
            frozen_model0_slots,
            &self.authored_class5,
            &self.authored_dragons,
            terrain,
            &self.map_chains,
            projectiles,
        );
        if killed {
            self.decrement_source_creature_population();
        }

        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_class5[source_index] = source;
        self.authored_class5_runtime[runtime_index] = runtime;
        self.authored_dragons[state_index] = state;
        Ok(self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok())
    }

    /// Run undamaged `sub_1EF70 -> sub_1C310(..., sub_1CC20)`. The callback
    /// owns movement, target validation, aiming, range/cadence, and the launch
    /// intent. The campaign adapter owns the shared NewEvent allocation and
    /// publishes sound 8 only when that allocation succeeds.
    pub(crate) fn step_authored_dragon_attack_slot(
        &mut self,
        source_slot: u16,
        target: Option<GoatPlayerTarget>,
        frozen_model0_slots: &[u16],
        terrain: &SessionTerrain,
        prelude_done: bool,
    ) -> std::result::Result<DragonAttackStep, String> {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
                && source.action == DRAGON_ATTACK_ACTION
        }) else {
            return Ok(DragonAttackStep::default());
        };
        let state_index = self
            .authored_dragons
            .iter()
            .position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no runtime sidecar"))?;
        let runtime_index = self
            .authored_class5_runtime
            .iter()
            .position(|runtime| runtime.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no class-5 runtime"))?;

        let mut source = self.authored_class5[source_index];
        let mut state = self.authored_dragons[state_index];
        let mut runtime = self.authored_class5_runtime[runtime_index];
        let (killed, fireball, _tail_due) = portable::attack(
            &mut source,
            &mut runtime,
            &mut state,
            &self.authored_dragon_parts,
            target,
            frozen_model0_slots,
            &self.authored_class5,
            &self.authored_dragons,
            terrain,
            prelude_done,
        );
        if killed {
            self.decrement_source_creature_population();
        }

        // sub_1EF70 invokes the 1CC20 constructor before its font and
        // vertical tails. Publish this pre-tail source so NewEvent and its
        // fixed-address reads observe the correct position and identity.
        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_class5[source_index] = source;
        self.authored_class5_runtime[runtime_index] = runtime;
        self.authored_dragons[state_index] = state;
        let live = self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok();
        Ok(DragonAttackStep {
            live,
            fireball: if live { fireball } else { None },
        })
    }

    /// Finish sub_1EF70 only after its projectile constructor and successful
    /// feedback have run. The source cursor owns the later common epilogue.
    pub(crate) fn finish_authored_dragon_attack_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        projectiles: &[DragonProjectileThreat],
    ) -> std::result::Result<bool, String> {
        let source_index = self.authored_class5.iter().position(|source| {
            source.active && source.source_entity_index == source_slot && source.model == DRAGON_MODEL
        }).ok_or_else(|| format!("Dragon attack tail {source_slot} lost its current source"))?;
        let state_index = self.authored_dragons.iter().position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon attack tail {source_slot} lost its current sidecar"))?;
        let mut source = self.authored_class5[source_index];
        let mut state = self.authored_dragons[state_index];
        portable::attack_tail(
            &mut source,
            &mut state,
            terrain,
            &self.map_chains,
            projectiles,
        );
        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_class5[source_index] = source;
        self.authored_dragons[state_index] = state;
        Ok(self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: source_slot, active: source.active,
            x: source.position.x, y: source.position.y,
        }).is_ok())
    }

    /// Run `sub_1EFD0 -> sub_1C560(..., 0)`: follow the Dragon root in the
    /// source `word_0x32` relation, inherit its target/action at descriptor
    /// cadence, and preserve the common motion and vertical tails.
    pub(crate) fn step_authored_dragon_link_slot(
        &mut self,
        source_slot: u16,
        frozen_model0_slots: &[u16],
        terrain: &SessionTerrain,
        projectiles: &[DragonProjectileThreat],
    ) -> std::result::Result<bool, String> {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
                && source.action == DRAGON_LINK_ACTION
        }) else {
            return Ok(false);
        };
        let state_index = self
            .authored_dragons
            .iter()
            .position(|state| state.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no runtime sidecar"))?;
        let runtime_index = self
            .authored_class5_runtime
            .iter()
            .position(|runtime| runtime.source_entity_index == source_slot)
            .ok_or_else(|| format!("Dragon source slot {source_slot} has no class-5 runtime"))?;

        let mut source = self.authored_class5[source_index];
        let mut state = self.authored_dragons[state_index];
        let mut runtime = self.authored_class5_runtime[runtime_index];
        let (killed, retaliation) = portable::linked(
            &mut source,
            &mut runtime,
            &mut state,
            &self.authored_dragon_parts,
            frozen_model0_slots,
            &self.authored_class5,
            &self.authored_dragons,
            terrain,
            &self.map_chains,
            projectiles,
        );
        if killed {
            self.decrement_source_creature_population();
        }
        if let Some((peer_slot, attacker)) = retaliation {
            if let Some(peer) = self
                .authored_class5
                .iter_mut()
                .find(|peer| peer.source_entity_index == peer_slot)
            {
                peer.word_0x96_150 = attacker;
                peer.action = DRAGON_ATTACK_ACTION;
            }
            if let Some(peer) = self
                .authored_dragons
                .iter_mut()
                .find(|peer| peer.source_entity_index == peer_slot)
            {
                peer.linked_entity_index = 0;
            }
        }
        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_class5[source_index] = source;
        self.authored_class5_runtime[runtime_index] = runtime;
        self.authored_dragons[state_index] = state;
        Ok(self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok())
    }

    #[cfg(test)]
    pub(crate) fn stage_authored_dragon_attack_prerequisite_for_test(
        &mut self,
        source_slot: u16,
        position: Position,
        phase: u8,
    ) -> bool {
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
        }) else {
            return false;
        };
        source.position = position;
        source.source_byte_3e = phase;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_ok()
    }

    /// Submit one `sub_10C80(a2 = 0)` mailbox write to a live Dragon root or
    /// body segment. The target consumes this mailbox only on its own numeric
    /// source visit.
    pub(crate) fn submit_authored_dragon_damage(
        &mut self,
        target_slot: u16,
        damage: i32,
        attacker: u16,
    ) -> bool {
        if damage <= 0 || attacker == 0 || !self.map_chains.is_linked(target_slot) {
            return false;
        }
        if let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.drawing_enabled
                && source.life >= 0
                && source.source_entity_index == target_slot
                && source.source_entity_index != attacker
                && source.model == DRAGON_MODEL
        }) {
            let Some(runtime) = self
                .authored_class5_runtime
                .iter_mut()
                .find(|runtime| runtime.source_entity_index == target_slot)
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
            return true;
        }
        let Some(part) = self.authored_dragon_parts.iter_mut().find(|part| {
            part.active
                && part.drawing_enabled
                && part.life >= 0
                && part.source_entity_index == target_slot
                && part.source_entity_index != attacker
                && part.model == DRAGON_MODEL
        }) else {
            return false;
        };
        part.pending_damage = if part.pending_word_0x62 == 0 {
            damage
        } else {
            part.pending_damage.wrapping_add(damage)
        };
        part.pending_word_0x62 = attacker;
        true
    }

    /// Run the action-232 Dragon-body callback. The segment follows its
    /// `word_0x32` predecessor first, then consumes its private damage
    /// mailbox. The scheduler remains the sole byte-0x3E epilogue owner.
    pub(crate) fn step_authored_dragon_part_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        predecessor: DragonPredecessor,
    ) -> bool {
        let Some(part_index) = self.authored_dragon_parts.iter().position(|part| {
            part.active && part.source_entity_index == source_slot && part.model == DRAGON_MODEL
        }) else {
            return false;
        };
        let mut part = self.authored_dragon_parts[part_index];
        if part.action == DRAGON_KILL_ACTION {
            // The source-arena wrapper owns phase-zero constructors and hide.
            return true;
        }
        if part.action != DRAGON_PART_ACTION {
            return false;
        }
        if part.source_byte_39 == 0 && part.source_byte_3e & 3 == 0 && predecessor.yaw.is_none() {
            return false;
        }
        let part = &mut self.authored_dragon_parts[part_index];
        if !portable::visit_part(part, predecessor, terrain) {
            return false;
        }
        self.source_rng.insert(source_slot, part.entity_rng);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: part.active,
                x: part.position.x,
                y: part.position.y,
            })
            .is_ok()
    }

    #[cfg(test)]
    pub(crate) fn stage_authored_dragon_part_position_for_test(
        &mut self,
        source_slot: u16,
        position: Position,
    ) -> bool {
        let Some(part) = self
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.active && part.source_entity_index == source_slot)
        else {
            return false;
        };
        part.position = position;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_ok()
    }

    /// Translate one existing Dragon family without changing its shape or
    /// identities, so a controller can revisit a recorded root geometry.
    #[cfg(test)]
    pub(crate) fn stage_authored_dragon_family_position_for_test(
        &mut self,
        root_slot: u16,
        position: Position,
    ) -> bool {
        let Some(root) = self.authored_class5.iter_mut().find(|root| {
            root.active && root.model == DRAGON_MODEL && root.source_entity_index == root_slot
        }) else { return false };
        let delta = Position {
            x: position.x.wrapping_sub(root.position.x),
            y: position.y.wrapping_sub(root.position.y),
            z: position.z.wrapping_sub(root.position.z),
        };
        root.position = position;
        let mut moved = vec![(root_slot, position)];
        for part in self.authored_dragon_parts.iter_mut().filter(|part| {
            part.active && part.entity_id == root_slot
        }) {
            part.position = Position {
                x: part.position.x.wrapping_add(delta.x),
                y: part.position.y.wrapping_add(delta.y),
                z: part.position.z.wrapping_add(delta.z),
            };
            moved.push((part.source_entity_index, part.position));
        }
        moved.into_iter().all(|(entity_index, position)| {
            self.map_chains.sync_entity(RenderableMapSeed {
                entity_index, active: true, x: position.x, y: position.y,
            }).is_ok()
        })
    }

    /// Stage only the already-proven terminal hide of one real Dragon root.
    /// The next ordinary source boundary still owns body propagation, map
    /// unlinking, slot/RNG release, and the frozen model-0 census used by the
    /// semantic extinction objective.
    #[cfg(test)]
    pub(crate) fn stage_authored_dragon_terminal_hide_for_test(
        &mut self,
        source_slot: u16,
    ) -> bool {
        let Some(source) = self.authored_class5.iter_mut().find(|source| {
            source.active
                && source.source_entity_index == source_slot
                && source.model == DRAGON_MODEL
        }) else {
            return false;
        };
        source.drawing_enabled = false;
        source.active = false;
        for part in &mut self.authored_dragon_parts {
            if part.active && part.entity_id == source_slot {
                part.drawing_enabled = false;
                part.active = false;
            }
        }
        true
    }
}
