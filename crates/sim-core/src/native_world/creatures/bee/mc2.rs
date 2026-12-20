//! MC2 arena/StageVar binding for the canonical Bee owner.

use super::{
    BeeActionContext, BeeActor, BeeCreatureOrigin, BeeCreatureRuntime, BeeEffects,
    BeeStageDescriptor, BeeStageRuntime,
};
use crate::campaign::source_arena::{SourceArena, SourceEntityHandle, SourceEntityView};
use crate::level_definition::BeeClassBinding;
use crate::native_world::{
    ArenaObjectKind, EconomyEvent, MapType, ParticleParameter, RuntimeRelation,
    RuntimeSnapshot, SessionTerrain, };
use crate::{Position, renderable_map_chain::RenderableMapSeed};

pub(crate) fn allocate_authored(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    authored_index: u16,
    position: Position,
    max_life: i32,
) -> Option<BeeCreatureRuntime> {
    allocate_placed(arena, terrain, BeeCreatureOrigin::AuthoredRecord { authored_index }, position, max_life)
}

pub(crate) fn allocate_placed(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    origin: BeeCreatureOrigin,
    mut position: Position,
    max_life: i32,
) -> Option<BeeCreatureRuntime> {
    use crate::FlightWorld;
    if terrain.map_type() != MapType::Day || max_life <= 0 {
        return None;
    }
    position.z = terrain.ground_height(position);
    let slot = arena.allocate_source_slot_with_terrain(terrain)?;
    let source = arena.objects.initialize_bee_creature_at_slot(
        slot,
        origin,
        position,
        0,
        0,
        17,
        0,
        0,
        None,
        max_life,
        terrain,
    )?;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)
        .expect("Bee initializer already validated this source map slot");
    Some(source)
}

pub(crate) fn allocate_morph(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    holder_slot: u16,
    parent_slot: u16,
    parent_id: u16,
    position: Position,
) -> Option<BeeCreatureRuntime> {
    if terrain.map_type() != MapType::Day {
        return None;
    }
    let slot = arena.allocate_source_slot_with_terrain(terrain)?;
    let position = if slot == parent_slot {
        Position::default()
    } else {
        position
    };
    let source = arena.objects.initialize_bee_creature_at_slot(
        slot,
        BeeCreatureOrigin::MorphSpell { holder_slot },
        position,
        if slot == parent_slot { 0 } else { parent_slot },
        if slot == parent_slot { slot } else { parent_id },
        23,
        0,
        12,
        None,
        crate::level_definition::BEE_CLASS_PROPERTIES.max_life,
        terrain,
    )?;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)
        .expect("Bee initializer already validated this source map slot");
    if let (Some(child), Some(parent)) = (arena.handle(slot), arena.handle(parent_slot))
        && child != parent
    {
        arena.bind_creature_parent(child, parent);
    }
    Some(source)
}

/// Source `sub_3A5B0`'s class-5 Army producer for Day-map Bee model 2.
/// Runtime and particles are part of the family-adapter contract; this native
/// constructor consumes neither because Bee owns its constructor phase and
/// has no particle-bound constructor.
pub(crate) fn allocate_summoned(
    arena: &mut SourceArena,
    _runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    _particles: &[ParticleParameter],
    position: Position,
    parent_slot: u16,
    owner_id: u16,
    holder_slot: u16,
) -> Result<Option<SourceEntityHandle>, String> {
    if terrain.map_type() != MapType::Day {
        return Ok(None);
    }
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    let Some(mut source) = arena.objects.initialize_bee_creature_at_slot(
        slot,
        BeeCreatureOrigin::SummonedSpell { holder_slot },
        position,
        parent_slot,
        owner_id,
        23,
        0,
        13,
        None,
        crate::level_definition::BEE_CLASS_PROPERTIES.max_life,
        terrain,
    ) else {
        return Err(format!(
            "Bee Army summon could not initialize allocated source slot{slot}"
        ));
    };

    super::bind_army_member(&mut source, parent_slot, owner_id);
    let Some(owned) = arena
        .objects
        .bee_creatures
        .iter_mut()
        .find(|owned| owned.active && owned.source_entity_index == slot)
    else {
        return Err(format!(
            "Bee Army summon lost typed source row at slot{slot}"
        ));
    };
    *owned = source;

    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)
        .map_err(|error| format!("Bee Army summon at slot{slot} lost its map link: {error}"))?;
    let handle = arena
        .handle(slot)
        .ok_or_else(|| format!("Bee Army summon lost generation-bound slot{slot}"))?;
    if let Some(parent) = arena.handle(parent_slot).filter(|parent| *parent != handle) {
        if !arena.bind_creature_parent(handle, parent) {
            return Err(format!(
                "Bee Army summon at slot{slot} lost its parent binding"
            ));
        }
    }
    Ok(Some(handle))
}

impl BeeStageRuntime for RuntimeSnapshot {
    fn descriptor(&self, index: u8) -> Option<BeeStageDescriptor> {
        if index == 0 || index > self.active_stage_variable_count() {
            return None;
        }
        let row = self.stage_variables.get(usize::from(index))?;
        let scalar = match row.relation {
            RuntimeRelation::AxisScalar(value) => value,
            _ => 0,
        };
        let actor = match row.relation {
            RuntimeRelation::LiveEntity(slot) | RuntimeRelation::LiveEntityIndex(slot) => slot,
            _ => 0,
        };
        Some(BeeStageDescriptor {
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

    fn bind(&mut self, index: u8) -> Option<BeeStageDescriptor> {
        let descriptor = self.descriptor(index)?;
        let phase = (self.stage_variables[usize::from(index)].word_2 >> 8) as u8 & 3;
        if !self.advance_stage_variable_counter(index) {
            return None;
        }
        let rejected = match descriptor.flags & 0x60 {
            0x20 => phase == 3,
            0x40 => phase & 1 != 0,
            0x60 => phase != 0,
            _ => false,
        };
        (!rejected).then_some(descriptor)
    }

    fn rearm_model_relations(&mut self) {
        for index in 1..=self.active_stage_variable_count() {
            let index = usize::from(index);
            let Some(row) = self.stage_variables.get_mut(index) else {
                continue;
            };
            if matches!(row.kind, 3 | 4 | 5 | 8 | 9) && row.flags as u8 & 6 == 6 {
                row.flags = (row.flags as u8 & !4) as i8;
                self.bytes[392 + index * 12 + 1] = row.flags as u8;
            }
        }
    }
}

/// Publish selected fields on the captured carrier before the first source
/// pass, so readers of that carrier observe the same class as its typed owner.
pub(crate) fn bind_captured_class(
    row: &mut crate::native_world::EntitySnapshot,
    binding: BeeClassBinding,
) {
    let overrides = binding.overrides;
    if let Some(value) = overrides.minimum_speed {
        row.record[136..138].copy_from_slice(&value.to_le_bytes());
    }
    if let Some(value) = overrides.maximum_speed {
        row.record[138..140].copy_from_slice(&value.to_le_bytes());
    }
    if let Some(value) = overrides.initial_speed {
        row.set_actual_speed(value);
    }
    if overrides.initial_mana.is_some() {
        row.set_mana(super::initial_mana(row.max_life, binding.properties));
    }
    if let Some(value) = overrides.attack_damage {
        row.set_subspell_index(value);
    }
    if let Some(value) = overrides.collision_half_width {
        row.record[88..90].copy_from_slice(&value.to_le_bytes());
    }
    if let Some(value) = overrides.collision_half_height {
        row.record[92..94].copy_from_slice(&value.to_le_bytes());
    }
    if let Some(value) = overrides.collision_vertical_offset {
        row.record[86..88].copy_from_slice(&value.to_le_bytes());
    }
}

/// Apply only declared instance fields, retaining package values when omitted.
/// A newborn's initial countdown is constructed from its phase; an imported
/// instance already owns a live countdown and must not be restarted.
pub(crate) fn bind_placed_profile(
    arena: &mut SourceArena,
    slot: u16,
    collision_offset: i16,
    binding: Option<BeeClassBinding>,
) -> Option<BeeCreatureRuntime> {
    let source = arena.objects.bee_creatures.iter_mut()
        .find(|source| source.active && source.source_entity_index == slot)?;
    source.collision_vertical_offset = collision_offset;
    if let Some(binding) = binding {
        bind_class(source, binding, true);
    }
    Some(*source)
}

pub(crate) fn bind_class(source: &mut BeeCreatureRuntime, binding: BeeClassBinding, newborn: bool) {
    let properties = binding.properties;
    let overrides = binding.overrides;
    source.properties = properties;
    source.vertical_step = properties.descent;
    source.action_window = i16::from(properties.scan_period);
    if let Some(value) = overrides.minimum_speed {
        source.minimum_speed = value;
    }
    if let Some(value) = overrides.maximum_speed {
        source.maximum_speed = value;
    }
    if let Some(value) = overrides.initial_speed {
        source.actual_speed = value;
    }
    if newborn || overrides.initial_mana.is_some() {
        source.mana = super::initial_mana(source.max_life, properties);
    }
    if let Some(value) = overrides.attack_damage {
        source.subspell_index = value;
    }
    if let Some(value) = overrides.collision_half_width {
        source.shift_rot_x = value as u16;
    }
    if let Some(value) = overrides.collision_half_height {
        source.shift_rot_y = value as u16;
    }
    if let Some(value) = overrides.collision_vertical_offset {
        source.collision_vertical_offset = value;
    }
    if newborn && overrides.scan_period.is_some() {
        source.source_byte_39 = super::initial_scan_countdown(source.source_byte_3e, properties.scan_period);
    }
}

/// Adopt captured source state without constructing a second instance.
/// The slot, RNG, incarnation and existing map membership are unchanged.
pub(crate) fn adopt_imported_bees(arena: &mut SourceArena) {
    adopt_imported_bees_with_policy(arena, |_| None);
}

pub(crate) fn adopt_imported_bees_with_policy(
    arena: &mut SourceArena,
    policy: impl Fn(
        crate::campaign::source_arena::SourceEntityHandle,
    ) -> Option<BeeClassBinding>,
) {
    let imported = arena
        .entities
        .iter()
        .filter(|row| row.active && row.class == 5 && row.model == 2)
        .filter(|row| {
            !arena
                .bee_creatures()
                .iter()
                .any(|bee| bee.source_entity_index == row.index)
        })
        .cloned()
        .collect::<Vec<_>>();
    for row in imported {
        let record = row.record_bytes();
        let word = |offset| u16::from_le_bytes([record[offset], record[offset + 1]]);
        let dword = |offset| {
            i32::from_le_bytes([
                record[offset],
                record[offset + 1],
                record[offset + 2],
                record[offset + 3],
            ])
        };
        let binding = arena.handle(row.index).and_then(&policy);
        let mut source = BeeCreatureRuntime {
            properties: crate::level_definition::BEE_CLASS_PROPERTIES,
            source_entity_index: row.index,
            entity_id: row.source_id,
            entity_rng: row.entity_rng,
            origin: BeeCreatureOrigin::InitialPackage,
            parent_entity_index: word(44),
            source_class: row.class,
            model: row.model,
            action: row.action,
            minimum_speed: row.minimum_speed(),
            maximum_speed: word(138) as i16,
            actual_speed: row.actual_speed,
            control_flags: row.control_flags,
            mana: row.mana,
            max_life: row.max_life,
            life: row.life,
            pending_damage: dword(98),
            pending_attacker_entity_index: word(102),
            damage_attacker_entity_index: row.word_26(),
            kill_credit_entity_index: row.word_24(),
            subspell_index: row.subspell_index,
            dword_0x10: row.source_dword_10(),
            target_entity_index: Some(row.source_word_96()).filter(|slot| *slot != 0),
            yaw: row.yaw,
            pitch: row.pitch,
            roll: row.source_roll(),
            source_byte_3e: row.phase,
            source_byte_39: i16::from(record[61]),
            vertical_step: crate::level_definition::BEE_CLASS_PROPERTIES.descent,
            action_window: i16::from(crate::level_definition::BEE_CLASS_PROPERTIES.scan_period),
            stage_var1: record[76],
            stage_var2: record[77],
            stage_target: None,
            last_sound_id: 0,
            linked_peer_entity_index: row.word_32(),
            linked_child_entity_index: row.word_34(),
            stage_relation: word(78),
            stage_remaining: word(50) as i16,
            stage_duration: word(52) as i16,
            proximity_delay: record[62],
            position: row.position,
            particle_index: word(94),
            shift_rot_x: row.array_pitch() as u16,
            shift_rot_y: row.array_fov() as u16,
            collision_vertical_offset: row.array_yaw(),
            phase: row.phase,
            drawing_enabled: !row.drawing_disabled(),
            active: true,
        };
        if let Some(binding) = binding {
            bind_class(&mut source, binding, false);
        }
        arena.objects.source_rng.insert(row.index, row.entity_rng);
        arena.objects.bee_creatures.push(source);
        let old = &mut arena.entities[usize::from(row.index)];
        old.active = false;
        old.record[2] = 0;
    }
}

/// Resolve current occupants, then order by each frozen source membership.
/// The retained reset record cannot shadow a newer typed occupant at its slot.
pub(crate) fn actor_rows(
    arena: &SourceArena,
    frozen_models: &[Vec<u16>; 29],
    frozen_players: &[u16],
    local: Option<(u16, Position, i16, i16)>,
) -> Vec<BeeActor> {
    let relations = crate::native_world::creatures::archer::mc2::relations_in_arena(arena);
    use super::super::target_rows::SlotTable;

    // Membership follows the frozen lists. Pose and links must be read
    // again each visit, even when the same slot is in more than one list.
    #[derive(Default)]
    struct Member<'a> {
        player: bool,
        models: u32,
        bee: Option<&'a BeeCreatureRuntime>,
        archer_child: Option<u16>,
    }
    let mut members = SlotTable::<Member>::default();
    for &slot in frozen_players {
        members.at(slot).player = true;
    }
    for (model, slots) in frozen_models.iter().enumerate() {
        for &slot in slots {
            members.at(slot).models |= 1 << model;
        }
    }
    for source in arena.bee_creatures().iter().filter(|row| row.active) {
        members
            .at(source.source_entity_index)
            .bee
            .get_or_insert(source);
    }
    for state in arena.authored_class5_archer() {
        members
            .at(state.source_entity_index)
            .archer_child
            .get_or_insert(state.word_0x34);
    }
    let mut rows = Vec::with_capacity(relations.len());
    let mut current = SlotTable::default();
    for relation in relations {
        let target = relation.target;
        let member = members.at(relation.slot);
        let family = member.models & (1 << 2) != 0;
        let raw = arena.entities.get(usize::from(relation.slot));
        let mut row = BeeActor {
            slot: relation.slot,
            source_id: relation.source_id,
            class: target.class,
            model: target.model,
            action: target.action,
            position: target.position,
            life: target.life,
            control_flags: target.control_flags,
            target: target.word_0x96_150,
            attacker: relation.attacker,
            killer: raw.map_or(0, |raw| raw.word_24()),
            peer: target.word_0x32,
            child: raw.map_or(0, |raw| raw.word_34()),
            parent: relation.parent,
            stage_index: relation.stage_index,
            stage_mode: relation.stage_mode,
            stage_relation: relation.stage_relation,
            yaw: relation.yaw,
            roll: relation.roll,
            actual_speed: target.actual_speed,
            maximum_speed: target.maximum_speed,
            half_width: relation.half_width,
            height_offset: raw.map_or(0, |raw| raw.array_yaw()),
            frozen_class3_member: member.player,
            frozen_class5_member: target.class == 5
                && target.model < 32
                && member.models & (1 << target.model) != 0,
            frozen_family_member: target.class == 5 && target.model == 2 && family,
        };
        if let Some(source) = member.bee {
            row = source.projection(family);
        } else if let Some(child) = member.archer_child {
            row.child = child;
        }
        if let Some((slot, position, yaw, roll)) = local
            && row.slot == slot
        {
            row.position = position;
            row.yaw = yaw;
            row.roll = roll;
        }
        current.insert(row.slot, row);
    }
    for slot in frozen_players.iter().chain(frozen_models.iter().flatten()) {
        if let Some(row) = current.at(*slot).take() {
            rows.push(row);
        }
    }
    rows.extend(current.into_values());
    rows
}

pub(crate) fn stage_prepass_in_arena(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    frozen_models: &[Vec<u16>; 29],
    frozen_players: &[u16],
    local: Option<(u16, Position, i16, i16)>,
) {
    adopt_imported_bees(arena);
    for slot in &frozen_models[2] {
        import_source_alliance_control(arena, *slot);
    }
    let rows = actor_rows(arena, frozen_models, frozen_players, local);
    for slot in &frozen_models[2] {
        if let Some(source) = arena
            .objects
            .bee_creatures
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == *slot)
        {
            super::stage_prepass(source, runtime, &rows);
        }
        publish_source_alliance_control(arena, *slot);
    }
}

pub(crate) fn proximity_prepass_in_arena(
    arena: &mut SourceArena,
    frozen: &[u16],
    player: Position,
) {
    proximity_prepass_in_arena_for_players(arena, frozen, &[player]);
}

pub(crate) fn proximity_prepass_in_arena_for_players(
    arena: &mut SourceArena,
    frozen: &[u16],
    players: &[Position],
) {
    for slot in frozen {
        let Some(index) = arena
            .objects
            .bee_creatures
            .iter()
            .position(|source| source.active && source.source_entity_index == *slot)
        else {
            continue;
        };
        let Some(player) = crate::native_world::creatures::proximity::nearest_player_position(
            arena.objects.bee_creatures[index].position,
            players,
        ) else {
            continue;
        };
        let child_value = super::proximity_prepass(&mut arena.objects.bee_creatures[index], player);
        let mut child = arena.objects.bee_creatures[index].linked_child_entity_index;
        if let Some(value) = child_value {
            for _ in 0..arena.objects.bee_creatures.len() {
                let Some(row) = arena
                    .objects
                    .bee_creatures
                    .iter_mut()
                    .find(|source| source.active && source.source_entity_index == child)
                else {
                    break;
                };
                row.source_byte_39 = i16::from(value);
                child = row.linked_child_entity_index;
            }
        }
    }
}

pub(crate) fn bind_authored_route(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    slot: u16,
    index: u8,
) {
    import_source_alliance_control(arena, slot);
    if let Some(source) = arena
        .objects
        .bee_creatures
        .iter_mut()
        .find(|source| source.active && source.source_entity_index == slot)
    {
        super::bind_stage(source, index, runtime);
    }
    publish_source_alliance_control(arena, slot);
}

/// The Alliance impact kernel still writes its source fields into the retained
/// entity row. Apply those writes only while that exact slot and source id
/// still name the current generation-bound typed Bee.
fn exact_source_bee_row(arena: &SourceArena, source: BeeCreatureRuntime) -> bool {
    if !source.active || source.source_class != 5 || source.model != 2 {
        return false;
    }
    let Some(handle) = arena.handle(source.source_entity_index) else {
        return false;
    };
    if !matches!(
        arena.resolve(handle),
        Some(SourceEntityView::Dynamic(
            ArenaObjectKind::BeeCreature
        ))
    ) {
        return false;
    }
    arena
        .entities
        .get(usize::from(source.source_entity_index))
        .is_some_and(|row| {
            row.index == source.source_entity_index
                && row.source_id == source.entity_id
                && row.class == source.source_class
                && row.model == source.model
        })
}

/// Whether the current typed Bee can consume an Alliance write to its
/// retained source row. The impact adapter uses the same identity rule when
/// binding the new parent generation.
pub(crate) fn alliance_shadow_matches_current_bee(arena: &SourceArena, slot: u16) -> bool {
    arena.objects.bee_creatures.iter()
        .find(|source| source.active && source.source_entity_index == slot)
        .is_some_and(|source| exact_source_bee_row(arena, *source))
}

/// Borrow the current typed Bee as the source fields consumed by the
/// Alliance kernel. This temporary projection is never installed as an
/// independent arena actor or used as an authoritative compatibility row.
pub(crate) fn alliance_projection(
    arena: &SourceArena,
    slot: u16,
) -> Option<crate::native_world::EntitySnapshot> {
    let handle = arena.handle(slot)?;
    if !matches!(arena.resolve(handle), Some(SourceEntityView::Dynamic(ArenaObjectKind::BeeCreature))) {
        return None;
    }
    let source = arena.objects.bee_creatures.iter().find(|row| {
        row.active && row.source_entity_index == slot && row.source_class == 5 && row.model == 2
    })?;
    let mut row = arena.entities.get(usize::from(slot))?.clone();
    row.active = true;
    row.record[2] = 1;
    row.source_id = source.entity_id;
    row.record[30..32].copy_from_slice(&source.entity_id.to_le_bytes());
    row.class = source.source_class;
    row.model = source.model;
    row.record[67] = source.source_class;
    row.record[68] = source.model;
    row.set_source_action(source.action);
    row.set_position(source.position);
    row.set_life(source.life);
    row.set_control_flags((source.control_flags & !0x400) | if source.drawing_enabled { 0 } else { 0x400 });
    row.record[44..46].copy_from_slice(&source.parent_entity_index.to_le_bytes());
    row.record[50..52].copy_from_slice(&source.stage_remaining.to_le_bytes());
    row.record[52..54].copy_from_slice(&source.stage_duration.to_le_bytes());
    row.record[76] = source.stage_var1;
    row.record[77] = source.stage_var2;
    row.record[78..80].copy_from_slice(&source.stage_relation.to_le_bytes());
    row.record[154..156].copy_from_slice(&source.target_entity_index.unwrap_or(0).to_le_bytes());
    Some(row)
}

/// Transfer only a successful impact back to the same live Bee generation.
/// Retain the caster generation even when its slot has already gone away.
pub(crate) fn apply_alliance_takeover(
    arena: &mut SourceArena,
    child: SourceEntityHandle,
    row: &crate::native_world::EntitySnapshot,
    parent: Option<SourceEntityHandle>,
) -> Result<bool, String> {
    let slot = child.source_slot;
    if row.index != slot || (row.class, row.model) != (5, 2)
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
            return Err(format!("Alliance Bee {slot} lost its parent binding"));
        }
    }
    let source = arena.objects.bee_creatures.iter_mut().find(|source| {
        source.active && source.source_entity_index == slot && source.source_class == 5 && source.model == 2
    }).ok_or_else(|| format!("Alliance Bee {slot} lost its typed carrier"))?;
    source.action = row.action;
    source.parent_entity_index = parent_slot;
    source.stage_var1 = row.record[76];
    source.stage_var2 = row.record[77];
    source.stage_relation = u16::from_le_bytes([row.record[78], row.record[79]]);
    source.stage_remaining = i16::from_le_bytes([row.record[50], row.record[51]]);
    source.stage_duration = i16::from_le_bytes([row.record[52], row.record[53]]);
    source.target_entity_index = Some(row.source_word_96()).filter(|target| *target != 0);
    publish_source_alliance_control(arena, slot);
    Ok(true)
}

/// Import the source Alliance control write before the ordinary typed Bee
/// callback. StageVar2=14 with StageVar1=0 is the kernel's exact transition.
fn import_source_alliance_control(arena: &mut SourceArena, slot: u16) {
    let Some(index) = arena
        .objects
        .bee_creatures
        .iter()
        .position(|source| source.active && source.source_entity_index == slot)
    else {
        return;
    };
    let source = arena.objects.bee_creatures[index];
    if !exact_source_bee_row(arena, source) {
        return;
    }
    let Some(raw) = arena.entities.get(usize::from(slot)) else {
        return;
    };
    if raw.record[76] != 0 || raw.record[77] != 14 {
        return;
    }
    let action = raw.action;
    let parent = u16::from_le_bytes([raw.record[44], raw.record[45]]);
    let stage_relation = u16::from_le_bytes([raw.record[78], raw.record[79]]);
    let stage_remaining = i16::from_le_bytes([raw.record[50], raw.record[51]]);
    let stage_duration = i16::from_le_bytes([raw.record[52], raw.record[53]]);
    let target = u16::from_le_bytes([raw.record[154], raw.record[155]]);
    let source = &mut arena.objects.bee_creatures[index];
    source.action = action;
    source.parent_entity_index = parent;
    source.stage_var1 = raw.record[76];
    source.stage_var2 = raw.record[77];
    source.stage_relation = stage_relation;
    source.stage_remaining = stage_remaining;
    source.stage_duration = stage_duration;
    source.target_entity_index = Some(target).filter(|target| *target != 0);
}

/// Keep the retained row's Alliance control fields as a shadow of typed Bee
/// authority so the next source impact cannot replay stale countdown state.
fn publish_source_alliance_control(arena: &mut SourceArena, slot: u16) {
    let Some(source) = arena
        .objects
        .bee_creatures
        .iter()
        .find(|source| source.active && source.source_entity_index == slot)
        .copied()
    else {
        return;
    };
    if !exact_source_bee_row(arena, source) {
        return;
    }
    let raw = &mut arena.entities[usize::from(slot)];
    raw.set_source_action(source.action);
    raw.record[44..46].copy_from_slice(&source.parent_entity_index.to_le_bytes());
    raw.record[76] = source.stage_var1;
    raw.record[77] = source.stage_var2;
    raw.record[78..80].copy_from_slice(&source.stage_relation.to_le_bytes());
    raw.record[50..52].copy_from_slice(&source.stage_remaining.to_le_bytes());
    raw.record[52..54].copy_from_slice(&source.stage_duration.to_le_bytes());
    raw.record[154..156].copy_from_slice(&source.target_entity_index.unwrap_or(0).to_le_bytes());
}

/// Allocations and map writes remain on the one arena. Contact and player XP
/// are returned for composition with their existing authoritative domains.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_in_arena(
    arena: &mut SourceArena,
    runtime: &RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    slot: u16,
    frozen_models: &[Vec<u16>; 29],
    frozen_players: &[u16],
    local: Option<(u16, Position, i16, i16)>,
    mut actors: Option<crate::native_world::area_damage::ActorDomains<'_>>,
) -> Result<BeeEffects, String> {
    import_source_alliance_control(arena, slot);
    let index = arena
        .objects
        .bee_creatures
        .iter()
        .position(|source| source.active && source.source_entity_index == slot)
        .ok_or_else(|| format!("Bee source slot {slot} is absent"))?;
    let source_generation = arena.slot_generation(slot);
    let before = arena.objects.bee_creatures[index];
    let mut rows = actor_rows(arena, frozen_models, frozen_players, local);
    // The target's vertical shape belongs to its current carrier. A newly
    // allocated Goat/Archer must not inherit a previous raw row's array.yaw.
    // Only the chase reads its current target's height. Stage pursuit
    // can choose a different actor below and needs the new target's width.
    // Keep the full actor list for selection, links and damage attribution.
    let stage_pursuit = before.action == 23
        && matches!(before.stage_var2, 3..=5)
        && before.source_byte_3e & 7 == 0;
    for row in &mut rows {
        if !stage_pursuit && !(before.action == 18 && before.target_entity_index == Some(row.slot)) {
            continue;
        }
        if let Some(current) = crate::native_world::area_damage::source_actor(
            arena,
            actors.as_mut().map(|domains| domains.reborrow()),
            row.slot,
        ) {
            row.half_width = current.shape.half_width;
            row.height_offset = current.shape.vertical_offset;
        }
    }
    let mut pointers = std::collections::BTreeSet::new();
    if matches!(before.stage_var2, 13 | 14 | 16 | 17) {
        // The typed Bee owns these fields; its retained raw row is only a shadow.
        let mut shadow = arena.entities[usize::from(slot)].clone();
        shadow.record[77] = before.stage_var2;
        shadow.record[44..46].copy_from_slice(&before.parent_entity_index.to_le_bytes());
        shadow.record[154..156]
            .copy_from_slice(&before.target_entity_index.unwrap_or(0).to_le_bytes());
        shadow.record[102..104].copy_from_slice(&before.damage_attacker_entity_index.to_le_bytes());
        pointers = crate::native_world::source_target::alliance_direct_references(arena, &shadow)?;
        pointers.extend(
            crate::native_world::source_target::summoned_direct_references(arena, &shadow)?,
        );
    }
    // sub_1F6D0 reads the word96 slot's position and array.yaw before
    // sub_1C310 validates the target. The slot can already have been freed
    // by the pass-start drawing cleanup, but its current physical record is
    // still readable until NewEvent replaces it.
    if before.action == 18
        && let Some(target) = before.target_entity_index.filter(|target| *target != 0)
        && arena.objects.live_arena_kind(target).is_none()
        && arena
            .entities
            .get(usize::from(target))
            .is_some_and(|raw| !raw.active)
    {
        pointers.insert(target);
    }
    for pointer in pointers {
        if rows.iter().any(|row| row.slot == pointer) {
            continue;
        }
        let Some(parent) = crate::native_world::creatures::archer::mc2::alliance_parent_relation(arena, pointer)? else {
            continue;
        };
        let target = parent.target;
        let raw = &arena.entities[usize::from(parent.slot)];
        rows.push(BeeActor {
            slot: parent.slot,
            source_id: parent.source_id,
            class: target.class,
            model: target.model,
            action: target.action,
            position: target.position,
            life: target.life,
            control_flags: target.control_flags,
            target: target.word_0x96_150,
            attacker: parent.attacker,
            killer: raw.word_24(),
            peer: target.word_0x32,
            child: raw.word_34(),
            parent: parent.parent,
            stage_index: parent.stage_index,
            stage_mode: parent.stage_mode,
            stage_relation: parent.stage_relation,
            yaw: parent.yaw,
            roll: parent.roll,
            actual_speed: target.actual_speed,
            maximum_speed: target.maximum_speed,
            half_width: parent.half_width,
            height_offset: raw.array_yaw(),
            frozen_class3_member: false,
            frozen_class5_member: false,
            frozen_family_member: false,
        });
    }
    let child = arena.handle(slot);
    let generation_bound_stage = matches!(before.origin, BeeCreatureOrigin::MorphSpell { .. })
        && before.stage_var2 == 12;
    if generation_bound_stage
        && child.is_none_or(|child| {
            arena
                .creature_parent(child)
                .is_none_or(|parent| parent.source_slot != before.parent_entity_index)
        })
    {
        // Retain the existing Morph lifetime binding.
        rows.retain(|row| row.slot != before.parent_entity_index);
    }
    let stage = runtime.descriptor(before.stage_var1);
    let effects = super::step(
        &mut arena.objects.bee_creatures[index],
        &BeeActionContext {
            terrain,
            actors: &rows,
            stage,
        },
    );
    let after = arena.objects.bee_creatures[index];
    if !effects.callback_executed {
        publish_source_alliance_control(arena, slot);
        return Ok(effects);
    }
    arena.objects.source_rng.insert(slot, after.entity_rng);
    if let Some(hit) = effects.damage {
        arena
            .objects
            .events
            .push(EconomyEvent::DamageApplied {
                target_entity_index: after.entity_id,
                attacker_entity_index: hit.attacker,
                damage: hit.damage,
                lethal: after.life < 0,
            });
    }
    if let Some(update) = effects.peer_update
        && let Some(peer) = arena
            .objects
            .bee_creatures
            .iter_mut()
            .find(|peer| peer.active && peer.source_entity_index == update.slot)
    {
        peer.action = update.action;
        peer.target_entity_index = Some(update.target).filter(|slot| *slot != 0);
        peer.linked_peer_entity_index = update.peer;
    }
    if effects.kill_linked_children {
        let mut child = before.linked_child_entity_index;
        for _ in 0..arena.objects.bee_creatures.len() {
            let Some(row) = arena
                .objects
                .bee_creatures
                .iter_mut()
                .find(|source| source.active && source.source_entity_index == child)
            else {
                break;
            };
            row.action = 21;
            child = row.linked_child_entity_index;
        }
    }
    if let Some(flags) = effects.linked_blink_flags {
        let mut child = before.linked_child_entity_index;
        for _ in 0..arena.objects.bee_creatures.len() {
            let Some(row) = arena
                .objects
                .bee_creatures
                .iter_mut()
                .find(|source| source.active && source.source_entity_index == child)
            else {
                break;
            };
            row.control_flags = (row.control_flags & !0x0600_0000) | flags;
            child = row.linked_child_entity_index;
        }
    }
    if let Some(killer) = effects.kill_credit
        && rows.iter().any(|row| {
            row.slot == killer
                && row.class == 3
                && row.model == 0
                && row.source_id != after.entity_id
        })
    {
        arena.objects.record_authored_creature_kill(killer);
    }
    if effects.population_decrement {
        arena.objects.decrement_source_creature_population();
    }
    if effects.death_conversion {
        // The kernel reports its final hidden state, but KillEntity keeps
        // the current source pointer visible through both constructors.
        arena.objects.bee_creatures[index].drawing_enabled = true;
        if after.mana > 0 {
            let owner = arena.objects.source_owner(slot);
            crate::world::effects::spawn_death_mana_sphere(
                arena,
                terrain,
                slot,
                after.position,
                after.yaw,
                after.mana,
                owner,
            )?;
            // 36BA0 clears this relation after the attempt, even if NewEvent
            // fails. It is distinct from the source id copied to the burst.
            crate::world::effects::clear_replacement_mana_owner(arena, slot)?;
            arena.objects.source_owner.insert(slot, 0);
        }
        // The mana allocation may have changed the fixed-address parent.
        // KillEntity reads that current address before constructing its burst.
        let current = crate::native_world::source_target::read(
            arena,
            crate::native_world::source_target::Context::default(),
            slot,
        )?
        .ok_or_else(|| format!("Bee death lost source address {slot}"))?;
        let burst = if current.control_flags & 0x0010_0000 == 0 {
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
        if !crate::world::effects::hide_birth_replacement(arena, slot, burst)? {
            if arena.slot_generation(slot) != source_generation {
                return Err(format!("Bee death cannot hide replacement at source slot {slot}"));
            }
            let source = arena
                .objects
                .bee_creatures
                .iter_mut()
                .find(|source| source.active && source.source_entity_index == slot)
                .ok_or_else(|| format!("Bee death lost typed source at slot {slot}"))?;
            source.drawing_enabled = false;
        }
    }
    if effects.expire_effect {
        if effects.summon_expire_effect {
            crate::world::effects::summon_expiry::spawn_visual(
                arena,
                terrain,
                after.position,
                particles,
            )?;
        }
        crate::world::effects::allocate(
            arena,
            terrain,
            sim_definition::adapter::mc2_effect_definition(
                crate::level_definition::EffectKind::Impact,
            ),
            after.position,
            particles,
        )?;
    }
    // CopyEntityPosition still publishes the current fixed-address row even
    // after hide. A NewEvent replacement must not use the old Bee's pose.
    let replaced = arena.slot_generation(slot) != source_generation;
    let position = if replaced {
        crate::native_world::source_target::read(
            arena,
            crate::native_world::source_target::Context::default(),
            slot,
        )?
        .ok_or_else(|| format!("Bee tail lost source address {slot}"))?
        .position
    } else {
        after.position
    };
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    if !replaced && !after.drawing_enabled {
        arena.objects.deferred_bee_reclaims.insert(slot);
    }
    publish_source_alliance_control(arena, slot);
    Ok(effects)
}

// Direct callback seams used by existing source-kernel regression checks.
// Shipping callbacks use step_in_arena with current authoritative targets.
#[cfg(test)]
impl crate::native_world::WorldObjectState {
    pub fn acquire_authored_bee_target(
        &mut self,
        slot: u16,
        candidates: &[(u16, Position, u32)],
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        let source = self
            .bee_creatures
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)?;
        if source.action != 17 {
            return None;
        }
        let actors = candidates
            .iter()
            .map(|&(slot, position, flags)| {
                let mut row = source.projection(false);
                row.slot = slot;
                row.source_id = slot;
                row.class = 3;
                row.model = 0;
                row.position = position;
                row.control_flags = flags;
                row.frozen_class3_member = true;
                row
            })
            .collect::<Vec<_>>();
        let mut effects = BeeEffects::default();
        super::action17(
            source,
            &BeeActionContext {
                terrain,
                actors: &actors,
                stage: None,
            },
            &mut effects,
        );
        self.source_rng.insert(slot, source.entity_rng);
        (source.action == 18)
            .then_some(source.target_entity_index)
            .flatten()
    }

    pub fn step_authored_bee_slot(
        &mut self,
        slot: u16,
        target: Option<Position>,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(index) = self
            .bee_creatures
            .iter()
            .position(|row| row.active && row.source_entity_index == slot)
        else {
            return false;
        };
        let before = self.bee_creatures[index];
        let mut actors = self
            .bee_creatures
            .iter()
            .filter(|row| row.active)
            .map(|row| row.projection(row.life >= 0))
            .collect::<Vec<_>>();
        if let (Some(target_slot), Some(position)) = (before.target_entity_index, target) {
            actors.retain(|row| row.slot != target_slot);
            let mut row = before.projection(false);
            row.slot = target_slot;
            row.source_id = target_slot;
            row.class = 3;
            row.model = 0;
            row.position = position;
            row.life = 1;
            row.control_flags = 8;
            row.height_offset = 0;
            row.frozen_class3_member = true;
            actors.push(row);
        }
        let stage = before.stage_target.map(|point| BeeStageDescriptor {
            kind: before.stage_var2,
            flags: 0,
            next: 0,
            point,
            actor: 0,
            model: 0,
            scalar: 0,
        });
        let effects = super::step(
            &mut self.bee_creatures[index],
            &BeeActionContext {
                terrain,
                actors: &actors,
                stage,
            },
        );
        let after = self.bee_creatures[index];
        if !effects.callback_executed {
            return false;
        }
        self.source_rng.insert(slot, after.entity_rng);
        if let Some(hit) = effects.damage {
            self.events.push(EconomyEvent::DamageApplied {
                target_entity_index: after.entity_id,
                attacker_entity_index: hit.attacker,
                damage: hit.damage,
                lethal: after.life < 0,
            });
        }
        if let Some(update) = effects.peer_update
            && let Some(peer) = self
                .bee_creatures
                .iter_mut()
                .find(|row| row.active && row.source_entity_index == update.slot)
        {
            peer.action = update.action;
            peer.target_entity_index = Some(update.target).filter(|slot| *slot != 0);
            peer.linked_peer_entity_index = update.peer;
        }
        if effects.death_conversion {
            let mut dying = before;
            self.step_authored_bee_death_tail(&mut dying, terrain);
        }
        if !after.drawing_enabled {
            self.deferred_bee_reclaims.insert(slot);
            return true;
        }
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: after.position.x,
                y: after.position.y,
            })
            .is_ok()
    }
}
