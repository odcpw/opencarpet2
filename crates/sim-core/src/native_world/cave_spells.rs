//! MC2 CaveIn identities and lossless state bindings. Decisions and collapse
//! geometry live in spells::cave; the shared arena supplies ordinary lifetimes.

use super::{
    EntitySnapshot, CampaignSpellState, MapType, ParticleParameter, RenderableMapSeed,
    SessionTerrain,
};
use crate::renderable_map_chain::search::{source_map_search_slots, source_search_offsets};
use crate::spells::cave::target_score;
use crate::{
    FlightWorld, Position,
    campaign::{source_arena::SourceArena, state::CanonicalRuntimeState},
    spells::cave::{
        CaveInCaster, CaveInEffect, CaveInHolder, CaveInProjectile, CaveInRule, CaveTerrain,
    },
};

/// sub_4E210's bare flyer, also selected by sub_6DCA0 for a Mine discharge.
/// The Cave restriction belongs to the player holder, not this constructor.
pub(crate) const SOURCE_CONSTRUCTOR: super::guided_projectile::Constructor =
    super::guided_projectile::Constructor {
        model: 30,
        action: 31,
        parameter: 60,
        particle: 211,
        speed: 384,
        maximum_speed: 8192,
        life: 8192 / 384,
        mana: 50,
    };

struct Terrain<'a>(&'a mut SessionTerrain);
impl CaveTerrain for Terrain<'_> {
    fn perimeter(&self, x: u8, y: u8, diameter: u16) -> (i32, i32) {
        let floor = crate::mc2_terrain::cave_perimeter_extrema(
            &self.0.planes.ground_heights,
            x,
            y,
            diameter,
            diameter,
        )
        .0;
        let ceiling = crate::mc2_terrain::cave_perimeter_extrema(
            &self.0.planes.secondary_heights,
            x,
            y,
            diameter,
            diameter,
        )
        .1;
        (floor, ceiling)
    }
    fn floor(&self, x: u8, y: u8) -> u8 {
        self.0.planes.ground_heights[super::terrain_index(x, y)]
    }
    fn ceiling(&self, x: u8, y: u8) -> u8 {
        self.0.planes.secondary_heights[super::terrain_index(x, y)]
    }
    fn write_floor(&mut self, x: u8, y: u8, height: i32, force_material: bool) {
        super::cave_features::write_ground(self.0, x, y, height, force_material, true);
    }
    fn write_ceiling(&mut self, x: u8, y: u8, height: u8) {
        self.0.planes.secondary_heights[super::terrain_index(x, y)] = height;
    }
    fn normalize(&mut self, x: u8, y: u8) {
        let i = super::terrain_index(x, y);
        if self.0.planes.secondary_heights[i] > self.0.planes.ground_heights[i] {
            self.0.planes.angles[i] &= 0xf7;
        } else {
            self.0.planes.secondary_heights[i] = self.0.planes.ground_heights[i];
            self.0.planes.angles[i] |= 8;
        }
    }
}

fn set_owner(row: &mut EntitySnapshot, owner: u16) {
    row.source_id = owner;
    row.record[30..32].copy_from_slice(&owner.to_le_bytes());
}

fn publish(arena: &mut SourceArena, terrain: &mut SessionTerrain, mut row: EntitySnapshot) -> Result<u16, String> {
    let slot = row.index;
    let position = row.position;
    row.set_control_flags(row.control_flags | 4);
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    Ok(slot)
}

/// sub_50A20 does not allocate outside Cave. This effect is never an economy
/// sidecar: its stage, wave and lifetime remain in this one raw source row.
pub(crate) fn construct_effect(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    position: Position,
    tier: u8,
) -> Result<Option<u16>, String> {
    if terrain.map_type != MapType::Cave {
        return Ok(None);
    }
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    let mut row =
        super::cave_features::new_event(slot, arena.objects.new_event_rng(slot), position);
    row.class = 10;
    row.model = 89;
    row.record[67] = 10;
    row.record[68] = 89;
    row.set_source_action(96);
    row.set_control_flags((row.control_flags & !9) | 1);
    row.set_life(40);
    // sub_67910's successful-delivery overrides, after sub_50A20.
    row.set_max_life(i32::from(tier));
    row.set_source_byte_46(0);
    publish(arena, terrain, row).map(Some)
}

pub(super) fn launch(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    shared: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    holder: &EntitySnapshot,
    parent: &EntitySnapshot,
    particles: &[ParticleParameter],
) -> Result<Option<u16>, String> {
    let Some(slot) = super::guided_projectile::construct(
        arena,
        terrain,
        particles,
        parent.position,
        Some(parent.index),
        parent.actual_speed,
        SOURCE_CONSTRUCTOR,
    )?
    else {
        return Ok(None);
    };
    let mut row = arena.entities[usize::from(slot)].clone();
    let base_position = row.position;
    let mut position = base_position;
    let hand = if parent.control_flags & 0x100 != 0 {
        Some(parent.yaw.wrapping_sub(512))
    } else if parent.control_flags & 0x200 != 0 {
        Some(parent.yaw.wrapping_add(512))
    } else {
        None
    };
    if let Some(yaw) = hand {
        crate::move_entity(&mut position, yaw, 0, 256);
        if terrain.ground_height(position) > position.z {
            position = base_position;
        }
    }
    position.z = position.z.wrapping_add(parent.array_fov());
    row.set_position(position);
    set_owner(&mut row, parent.source_id);
    row.record[42..44].copy_from_slice(&holder.index.to_le_bytes());
    row.record[71] = 10;
    row.record[72] = 89;
    let tier = holder.level_gate as u8;
    let rule = CaveInRule {
        power: holder.subspell_index,
        radius_tier: tier,
    };
    row.set_subspell_index(rule.projectile_power());
    row.set_source_byte_46(tier);
    row.set_mana(holder.mana);
    let auxiliary = shared.beyond_sight_auxiliary();
    let mut yaw = parent.yaw;
    let mut pitch = parent.pitch;
    if parent.index == shared.player_entity.index {
        yaw = yaw.wrapping_add(auxiliary.next_entity);
        pitch = pitch.wrapping_add(auxiliary.entity_index2);
    } else if let Some(player) = shared
        .players
        .iter()
        .find(|player| player.entity_index == parent.index)
    {
        if let Some(bytes) = player
            .record
            .get(super::PLAYER_LEGACY_RECORD_BYTES + 24..super::PLAYER_LEGACY_RECORD_BYTES + 28)
        {
            yaw = yaw.wrapping_add(i16::from_le_bytes([bytes[0], bytes[1]]));
            pitch = pitch.wrapping_add(i16::from_le_bytes([bytes[2], bytes[3]]));
        }
    }
    row.set_yaw(yaw);
    row.set_pitch(pitch);
    let mut axis = parent.position;
    crate::move_entity(&mut axis, yaw, 0, 4096);
    axis.z = terrain.ground_height(axis);
    row.record[158..160].copy_from_slice(&axis.x.to_le_bytes());
    row.record[160..162].copy_from_slice(&axis.y.to_le_bytes());
    row.record[162..164].copy_from_slice(&axis.z.to_le_bytes());
    if let Some(player) = shared
        .players
        .iter_mut()
        .find(|player| player.entity_index == parent.index)
        && let Some(aux) = player.type_str_164_auxiliary()
    {
        row.set_source_dword_10(i32::from(aux.byte_0x154_340));
        player.set_source_cast_auxiliary(0);
        if shared.local_player.entity_index == parent.index {
            shared.local_player = player.clone();
        }
    }
    if let Some(player) = core
        .players
        .iter_mut()
        .find(|player| player.entity_index == parent.index)
        && player.type_str_164_auxiliary().is_some()
    {
        player.set_source_cast_auxiliary(0);
    }
    let slot = publish(arena, terrain, row)?;
    shared.emit_projectile_delivery_launch(
        parent.index,
        super::spell_state::ProjectileLaunch::CaveIn,
    );
    Ok(Some(slot))
}

pub(crate) fn step_holder(
    shared: &mut CampaignSpellState,
    arena: &mut SourceArena,
    core: &mut CanonicalRuntimeState,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    slot: u16,
) -> Result<(), String> {
    let mut holder = shared
        .pickup(slot)
        .cloned()
        .ok_or("CaveIn holder missing")?;
    let parent_slot = holder.source_spell_parent_entity_index();
    // 6CFA0 does not dereference its parent/A4 outside the Cave/active gate.
    let mut parent = if terrain.map_type == MapType::Cave && holder.active_value > 0 {
        super::source_target::status_parent(arena, super::source_target::Context {
            spells: Some(shared), ..super::source_target::Context::default()
        }, parent_slot)?
    } else { None };
    let castle = match parent.as_ref() {
        Some(parent) if parent.life >= 0 && parent.mana >= 0 && holder.mana_regen != 0 =>
            super::source_target::status_castle_mana(arena, shared, parent)?,
        _ => None,
    };
    let mut state = CaveInHolder {
        active: holder.active_value,
        duration: holder.activation_value as i16,
        cooldown: u16::from_le_bytes([holder.record[58], holder.record[59]]),
        mana_cost: holder.max_mana,
        castle_mana_required: holder.mana_regen,
    };
    let mut caster = parent.as_ref().map(|row| CaveInCaster {
        life: row.life,
        mana: row.mana,
        mana_regen: row.mana_regen,
        castle_mana: castle,
    });
    let result = state.step(terrain.map_type == MapType::Cave, caster.as_mut());
    if result.launch {
        launch(
            arena,
            terrain,
            shared,
            core,
            &holder,
            parent.as_ref().ok_or("CaveIn launch lost parent")?,
            particles,
        )?;
    }
    if let (Some(parent), Some(caster)) = (parent.as_mut(), caster) {
        let before = parent.clone();
        parent.set_mana_regen(caster.mana_regen);
        super::source_target::commit_status_parent(arena, shared, None, &before, parent)?;
        if parent.active && parent.class == 3 && matches!(parent.model, 0 | 1)
            && matches!(parent.special_relation, super::EntitySpecialRelation::PlayerState(index)
                if shared.players.get(usize::from(index)).is_some_and(|row| row.entity_index == parent.index))
        {
            shared.sync_player_entity_from_authority(parent);
            if parent_slot == shared.player_entity.index {
                shared.sync_typed_spell_parent_caches_from_player_entity();
            }
        }
    }
    holder.active_value = state.active;
    holder.record[50..52].copy_from_slice(&state.active.to_le_bytes());
    holder.record[58..60].copy_from_slice(&state.cooldown.to_le_bytes());
    if result.cleanup
        && let Some(tier) = holder
            .source_word_2c()
            .checked_sub(1)
            .and_then(|tier| u8::try_from(tier).ok())
        && let Some(profile) = shared.callback_spell_profile(25, tier, parent_slot)
    {
        holder.apply_nyphur_spell_profile(profile, tier);
        holder.set_source_word_2c(0);
    }
    if let Some(target) = shared.pickup_mut(slot) {
        *target = holder.clone();
    }
    arena.entities[usize::from(slot)] = holder.clone();
    if let Some(fire) = core.context.spell_fire.as_mut()
        && let Some(target) = fire
            .holders
            .iter_mut()
            .find(|target| target.entity_index == slot)
    {
        target.active_value = holder.active_value;
        target.activation_value = holder.activation_value;
        target.level_gate = holder.level_gate;
        target.mana_cost = holder.mana_cost;
    }
    let kind = arena
        .objects
        .live_arena_cursor_rows()
        .into_iter()
        .find(|row| row.source_slot == slot)
        .map(|row| row.kind);
    let advanced = match kind {
        Some(super::ArenaObjectKind::SpellPickup) => {
            arena.objects.step_spell_pickup_slot(slot)
        }
        Some(super::ArenaObjectKind::SpellReplacement) => {
            arena.objects.step_spell_replacement_slot(slot)
        }
        _ => false,
    };
    if advanced && let Some(holder) = shared.pickup_mut(slot) {
        holder.set_phase(holder.phase.wrapping_add(1));
        arena.entities[usize::from(slot)] = holder.clone();
    }
    Ok(())
}

pub(crate) fn step_effect(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    slot: u16,
    current_class3_slots: &[u16],
) -> Result<Vec<(Position, i16)>, String> {
    let row = &mut arena.entities[usize::from(slot)];
    let mut state = CaveInEffect {
        position: row.position,
        radius_tier: row.max_life as u8,
        stage: row.record[74],
        life: row.life,
        wave_phase: row.source_word_2c(),
        smoke_emitted: u16::from_le_bytes([row.record[58], row.record[59]]) != 0,
        floor: i16::from_le_bytes([row.record[162], row.record[163]]),
    };
    let wizards = current_class3_slots.iter()
        .filter_map(|slot| arena.entities.get(usize::from(*slot)))
        // 311E0 follows the frozen class3 chain and reads only current model.
        .filter(|row| row.model == 0)
        .map(|row| row.position)
        .collect::<Vec<_>>();
    let visit = state.step(&mut Terrain(terrain), &wizards);
    let row = &mut arena.entities[usize::from(slot)];
    row.set_position(state.position);
    row.set_source_byte_46(state.stage);
    row.set_life(state.life);
    row.set_source_word_2c(state.wave_phase);
    row.record[58..60].copy_from_slice(&u16::from(state.smoke_emitted).to_le_bytes());
    row.record[162..164].copy_from_slice(&state.floor.to_le_bytes());
    if visit.hide {
        row.disable_drawing();
    }
    if visit.terrain_mutated {
        terrain.mutation_sequence = terrain.mutation_sequence.wrapping_add(1);
    }
    Ok(visit.smoke)
}

pub(crate) fn step_source(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    shared: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    slot: u16,
    parameters: &[[u8; super::ENTITY_PARAMETER_BYTES]],
    current_class3_slots: &[u16],
) -> Result<(), String> {
    let row = &arena.entities[usize::from(slot)];
    match (row.class, row.model, row.action) {
        (9, 30, 31) => step_projectile(arena, terrain, shared, core, slot, parameters),
        (10, 89, 96) => {
            for (position, yaw) in step_effect(arena, terrain, slot, current_class3_slots)? {
                if let Some(child) = arena.allocate_smoke13_with_terrain(position, terrain)
                    && let Some(row) = arena
                        .objects
                        .model59_smoke_children
                        .iter_mut()
                        .find(|row| row.source_entity_index == child)
                {
                    row.yaw = yaw;
                    row.max_speed = 512;
                    row.position = position;
                }
            }
            Ok(())
        }
        selector => Err(format!(
            "CaveIn callback received unrelated selector {selector:?}"
        )),
    }
}

/// Source sub_67910 delivers10/89 only after a successful ordinary collision
/// or flight expiry; a failed constructor keeps the flyer alive for retry.
pub(crate) fn step_projectile(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    shared: &mut CampaignSpellState,
    core: &mut CanonicalRuntimeState,
    slot: u16,
    parameters: &[[u8; super::ENTITY_PARAMETER_BYTES]],
) -> Result<(), String> {
    let mut row = arena.entities[usize::from(slot)].clone();
    let mut state = CaveInProjectile {
        position: row.position,
        yaw: row.yaw,
        pitch: row.pitch,
        roll: row.source_roll(),
        fov: row.fov,
        speed: row.actual_speed,
        min_speed: row.minimum_speed(),
        life: row.life,
        max_life: row.max_life,
        flags: row.control_flags,
        target: row.source_word_96(),
    };
    let guidance = if state.target != 0 {
        arena
            .entities
            .get(usize::from(state.target))
            .filter(|target| target.active)
            .map(|target| {
                (
                    target.index,
                    Position {
                        z: target.position.z.wrapping_add(if target.model == 2 {
                            0
                        } else {
                            target.array_yaw()
                        }),
                        ..target.position
                    },
                )
            })
    } else if state.flags & 2 == 0 {
        let marker_range = if let Some(owner) = arena
            .entities
            .get(usize::from(row.source_id))
            .filter(|owner| owner.active && owner.class == 3)
        {
            let parameter = owner
                .parameter_relation
                .and_then(|index| parameters.get(usize::from(index)))
                .ok_or("CaveIn source owner parameter missing")?;
            Some(u32::from(u16::from_le_bytes([
                parameter[28],
                parameter[29],
            ])))
        } else {
            None
        };
        let marker = arena
            .entities
            .iter()
            .filter(|target| {
                target.active
                    && target.class == 10
                    && target.model == 78
                    && target.word_32() == row.source_id
                    && i16::from_le_bytes([target.record[58], target.record[59]]) == -1
            })
            .filter(|target| {
                crate::angle_distance(
                    i32::from(row.yaw),
                    i32::from(crate::heading_for_positions(row.position, target.position) as i16),
                ) < 170
            })
            .min_by_key(|target| crate::distance_3d_wrapped(row.position, target.position))
            .filter(|target| {
                marker_range.is_some_and(|range| {
                    crate::distance_3d_wrapped(row.position, target.position) < range
                })
            })
            .map(|target| (target.index, target.position));
        let guidance_targets = if marker.is_none() {
            arena.objects.fireball_guidance_targets(&arena.entities)?
        } else {
            Vec::new()
        };
        marker
            .or_else(|| {
                guidance_targets
                    .into_iter()
                    .filter(|target| target.can_be_acquired_by(row.source_id))
                    .filter(|target| {
                        arena
                            .entities
                            .get(usize::from(target.source_slot))
                            .is_none_or(|target| target.control_flags & 0x20 == 0)
                    })
                    .filter_map(|target| {
                        target_score(row.position, row.yaw, row.pitch, target.top_position)
                            .map(|score| (score, target))
                    })
                    .min_by_key(|(score, _)| *score)
                    .map(|(_, target)| (target.source_slot, target.top_position))
            })
            .or_else(|| {
                // sub_67CB0 only tries model22's linked bodies when no ordinary
                // wizard/creature candidate qualified. Keep source chain order.
                let mut best = None;
                let mut best_score = u32::MAX;
                for root in arena.entities.iter().filter(|root| {
                    root.active
                        && !root.drawing_disabled()
                        && root.life >= 0
                        && root.class == 5
                        && root.model == 22
                        && root.record[61] != 0
                }) {
                    let mut next = root.word_34();
                    for _ in 0..arena.entities.len() {
                        if next == 0 {
                            break;
                        }
                        let Some(target) = arena
                            .entities
                            .get(usize::from(next))
                            .filter(|target| target.active)
                        else {
                            break;
                        };
                        let position = Position {
                            z: target.position.z.wrapping_add(target.array_yaw()),
                            ..target.position
                        };
                        if let Some(score) =
                            target_score(row.position, row.yaw, row.pitch, position)
                            && score < best_score
                        {
                            best = Some((target.index, position));
                            best_score = score;
                        }
                        next = target.word_34();
                    }
                }
                best
            })
    } else {
        None
    };
    let acquiring = state.target == 0 && state.flags & 2 == 0;
    state.advance(guidance);
    if acquiring
        && let Some((slot, _)) = guidance
        && let Some(target) = arena.entities.get_mut(usize::from(slot))
    {
        if target.class == 5 && target.model == 0 {
            target.record[61] = 32;
        }
        target.apply_source_sub_5ef70();
        if target.class == 3 {
            shared.sync_player_entity_from_authority(target);
        }
    }
    if acquiring
        && let Some((slot, _)) = guidance
        && let Some(dragon) =
            arena.objects.authored_class5.iter_mut().find(|source| {
                source.active && source.source_entity_index == slot && source.model == 0
            })
    {
        dragon.source_byte_39 = 32;
    }
    let targets = arena.objects.fireball_collision_targets(&arena.entities);
    let hit = source_map_search_slots(
        &arena.objects.map_chains,
        state.position,
        &source_search_offsets(1),
    )
    .into_iter()
    .find_map(|slot| {
        targets
            .iter()
            .find(|target| {
                target.source_slot == slot
                    && target.source_id != row.source_id
                    && (row.record[69] == 255
                        || arena.entities.get(usize::from(slot)).is_some_and(|target| {
                            target.active
                                && target.class == row.record[69]
                                && (row.record[70] == 255 || target.model == row.record[70])
                        }))
                    && crate::combat::collision::source_entities_overlap(
                        state.position,
                        row.array_pitch(),
                        row.array_yaw(),
                        row.array_fov(),
                        target.position,
                        target.half_width,
                        target.vertical_offset,
                        target.half_height,
                    )
            })
            .copied()
    });
    let mut reflection = None;
    if let Some(target) = hit
        .and_then(|hit| arena.entities.get(usize::from(hit.source_slot)))
        .filter(|target| target.active && target.control_flags & 0x8010 != 0)
    {
        use crate::spells::support::{
            ReboundProjectile, ReboundSpread, ReboundTarget, reflect_projectile,
        };
        let mut projectile = ReboundProjectile {
            owner: row.source_id,
            target: state.target,
            position: state.position,
            yaw: state.yaw,
            pitch: state.pitch,
            roll: state.roll,
            fov: state.fov,
            damage: row.subspell_index,
            mana: row.mana,
            life: state.life,
            max_life: state.max_life,
            rng: row.entity_rng,
        };
        if let Some(mana_after) = reflect_projectile(
            &mut projectile,
            ReboundTarget {
                source_id: target.source_id,
                flags: target.control_flags,
                mana: target.mana,
                position: target.position,
                fov: target.array_fov(),
            },
            ReboundSpread::Narrow,
        ) {
            state.position = projectile.position;
            state.yaw = projectile.yaw;
            state.pitch = projectile.pitch;
            state.roll = projectile.roll;
            state.fov = projectile.fov;
            state.life = projectile.life;
            state.target = projectile.target;
            set_owner(&mut row, projectile.owner);
            if let Some(target) = arena
                .entities
                .get(usize::from(projectile.target))
                .filter(|target| target.active)
            {
                row.record[69] = target.class;
                row.record[70] = target.model;
            }
            row.set_subspell_index(projectile.damage);
            row.set_entity_rng(projectile.rng);
            reflection = Some(super::support_spells::ReboundReflection {
                target_slot: target.index,
                mana_after,
            });
        }
    }
    if reflection.is_none() {
        let ground = terrain.ground_height(state.position);
        let ceiling = terrain
            .ceiling_height(state.position)
            .map(|height| height.wrapping_sub(row.array_fov()));
        let terrain_contact = hit.is_none()
            && (ground > state.position.z || ceiling.is_some_and(|limit| state.position.z > limit));
        let terminal = state.contact(
            ground,
            ceiling,
            hit.map(|hit| Position {
                z: hit.position.z.wrapping_add(hit.vertical_offset),
                ..hit.position
            }),
        );
        if terminal {
            let marker = hit
                .and_then(|hit| arena.entities.get(usize::from(hit.source_slot)))
                .filter(|target| {
                    target.active
                        && target.class == 10
                        && target.model == 78
                        && target.word_32() == row.source_id
                        && i16::from_le_bytes([target.record[58], target.record[59]]) == -1
                })
                .map(|target| target.index);
            if terrain_contact && terrain.material_mask(state.position) == 1 {
                if let Some(splash) = arena
                    .objects
                    .allocate_authored_model5_water_splash(state.position, terrain)
                {
                    if let Some(child) = arena
                        .objects
                        .authored_model5_water_splashes
                        .iter_mut()
                        .find(|child| child.source_entity_index == splash.source_entity_index)
                    {
                        child.entity_id = row.source_id;
                    }
                    arena
                        .objects
                        .source_owner
                        .insert(splash.source_entity_index, row.source_id);
                }
                row.disable_drawing();
            } else if let Some(marker) = marker {
                let _ = arena.objects.allocate_model0_child(
                    slot,
                    slot,
                    0,
                    state.position,
                    0x20004,
                    128,
                    128,
                );
                crate::mark_source_audio_call(crate::SourceAudioCallTag::SpellProjectileCapture);
                shared.emit_flight_effect(crate::FlightEvent::PrepareSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::CaveInCapture,
                    entity_index: slot,
                    player_index: -1,
                    sound_id: 26,
                });
                let holder_slot = row.word_26();
                if let Some(holder) = shared.pickup_mut(holder_slot) {
                    let family = i16::from(holder.model);
                    let tier = i16::from(holder.level_gate);
                    holder.active_value = 1;
                    holder.record[50..52].copy_from_slice(&1_i16.to_le_bytes());
                    arena.entities[usize::from(holder_slot)] = holder.clone();
                    let target = &mut arena.entities[usize::from(marker)];
                    target.record[58..60].copy_from_slice(&family.to_le_bytes());
                    target.record[56..58].copy_from_slice(&tier.to_le_bytes());
                }
                row.disable_drawing();
            } else if let Some(effect) =
                construct_effect(arena, terrain, state.position, row.record[74])?
            {
                let effect = &mut arena.entities[usize::from(effect)];
                set_owner(effect, row.source_id);
                effect.set_yaw(state.yaw);
                effect.set_pitch(state.pitch);
                effect.set_subspell_index(row.subspell_index);
                effect.set_source_word_96(hit.map_or(0, |hit| hit.source_slot));
                if hit.is_some() && row.word_26() != 0 {
                    // sub_65820 reads the model at the current physical
                    // holder address, not the projectile's original family.
                    let family = super::source_target::read(
                        arena,
                        super::source_target::Context {
                            spells: Some(shared),
                            ..super::source_target::Context::default()
                        },
                        row.word_26(),
                    )?
                    .ok_or_else(|| format!("CaveIn holder {} is outside the source arena", row.word_26()))?
                    .model;
                    super::simulation::award_family_spell_experience(
                        arena,
                        shared,
                        &mut core.players,
                        core.context.spell_fire.as_mut(),
                        row.source_id,
                        family,
                        1,
                    );
                }
                if let Some(hit) = hit
                    && let Some(parent) = arena
                        .entities
                        .get_mut(usize::from(row.source_id))
                        .filter(|parent| parent.active && parent.class == 3 && parent.model <= 1)
                {
                    parent.set_source_word_96(hit.source_slot);
                    shared.sync_player_entity_from_authority(parent);
                }
                row.disable_drawing();
            }
        }
    }
    row.set_position(state.position);
    row.set_yaw(state.yaw);
    row.set_pitch(state.pitch);
    row.set_source_roll(state.roll);
    row.set_fov(state.fov);
    row.set_actual_speed(state.speed);
    row.set_life(state.life);
    row.set_source_word_96(state.target);
    row.set_control_flags(state.flags | (row.control_flags & 0x400));
    publish(arena, terrain, row)?;
    if let Some(reflection) = reflection {
        super::support_spells::commit_reflection(shared, arena, core, reflection);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        PlayerCommand,
        native_world::{Mc2DispatchEvent, NativeWorld},
    };

    #[test]
    fn authored_cavein_pickup_carry_and_public_all_tiers_reach_live_geometry_and_cleanup() {
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        let packages = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj");
        let mut source = CampaignSession::open(
            packages.join("level24"),
            CampaignSelection::ordinary(24).unwrap(),
        )
        .expect("unfiltered source Cave24 opens");
        let pickup = source.simulation().entities()[147].clone();
        assert!(pickup.active);
        assert_eq!((pickup.class, pickup.model, pickup.action), (15, 25, 76));
        let owner = source.simulation().state.entity_index;
        for _ in 0..12 {
            let simulation = source.simulation_mut();
            simulation
                .set_entity_position(owner, pickup.position)
                .unwrap();
            simulation.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                simulation
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "{:?}",
                simulation.dispatch_events()
            );
            if simulation
                .shared_spells()
                .local_player()
                .enabled_spell_holders[25]
                == pickup.index
            {
                break;
            }
        }
        assert_eq!(
            source
                .simulation()
                .shared_spells()
                .local_player()
                .enabled_spell_holders[25],
            pickup.index
        );
        assert_eq!(
            source
                .simulation()
                .shared_spells()
                .pickup(pickup.index)
                .unwrap()
                .action,
            75
        );
        let learned = source
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders
            .iter()
            .enumerate()
            .filter_map(|(family, slot)| (*slot != 0).then_some(family as u8))
            .collect::<Vec<_>>();
        for tier in 0_u8..=2 {
            let profile = crate::spell_activation::spell_tier_profile(25, tier).unwrap();
            let mut campaign = CampaignSession::open(
                packages.join("level12"),
                CampaignSelection::ordinary(12).unwrap(),
            )
            .expect("unfiltered destination Cave12 opens");
            assert_eq!(
                campaign
                    .rebuild_for_spell_carry(&learned, Some(25))
                    .unwrap(),
                Some(25)
            );
            let simulation = campaign.simulation_mut();
            let owner = simulation.state.entity_index;
            let position = (0..256_u16)
                .flat_map(|y| {
                    (0..256_u16).map(move |x| Position {
                        x: (x << 8) + 128,
                        y: (y << 8) + 128,
                        z: 0,
                    })
                })
                .filter(|position| simulation.canonical_terrain().material_mask(*position) != 1)
                .max_by_key(|position| {
                    i32::from(
                        simulation
                            .canonical_terrain()
                            .ceiling_height(*position)
                            .unwrap(),
                    ) - i32::from(simulation.canonical_terrain().ground_height(*position))
                })
                .expect("real Cave12 nonwater casting room");
            let floor = simulation.canonical_terrain().ground_height(position);
            let roof = simulation
                .canonical_terrain()
                .ceiling_height(position)
                .unwrap();
            assert!(i32::from(roof) - i32::from(floor) > 4096);
            let position = Position {
                z: floor + (roof - floor) / 2,
                ..position
            };
            simulation
                .set_entity_position(owner, position)
                .unwrap();
            let castle = simulation
                .fixture_world_objects_mut()
                .build_castle(position, owner)
                .unwrap();
            assert!(
                simulation
                    .fixture_world_objects_mut()
                    .set_castle_mana_prerequisite_for_test(castle, 1_000_000)
            );
            let ui = crate::SOURCE_SPELL_INDEX_MAP
                .iter()
                .position(|family| *family == 25)
                .unwrap() as i8;
            simulation.step_outer_turn(
                PlayerCommand {
                    opcode: 31,
                    argument_1: ui,
                    argument_2: tier as i8,
                    ..Default::default()
                },
                0,
            );
            {
                let live = &mut simulation.session.state.live;
                live.core.state.target_speed = 0;
                live.core.state.actual_speed = 0;
                live.core.state.impulse_x = 0;
                live.core.state.impulse_y = 0;
                live.core.state.impulse_z = 0;
                let parent = &mut live.arena.entities[usize::from(owner)];
                parent.max_mana = 2_000_000;
                parent.record[144..148].copy_from_slice(&2_000_000_i32.to_le_bytes());
                parent.set_mana(500_000);
                parent.set_mana_regen(0);
                let parent = parent.clone();
                live.shared_spells
                    .sync_player_entity_from_authority(&parent);
                live.shared_spells.player_mana = parent.mana;
                live.shared_spells.caster.mana = parent.mana;
                live.shared_spells
                    .sync_typed_spell_parent_caches_from_player_entity();
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = parent.mana;
                }
                live.arena.objects.refresh_owner_mana_rows();
            }
            let holder = simulation
                .shared_spells()
                .local_player()
                .enabled_spell_holders[25];
            assert_eq!(
                simulation
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .level_gate,
                tier as i8
            );
            let before = simulation.canonical_terrain().planes().clone();
            let mana = simulation.shared_spells().player_entity().mana;
            let mut uncast = simulation.clone();
            let mut unfunded = simulation.clone();
            assert!(
                unfunded
                    .fixture_world_objects_mut()
                    .set_castle_mana_prerequisite_for_test(castle, profile.mana_regen - 1)
            );
            unfunded.step_outer_turn(
                PlayerCommand {
                    flags: 0x10,
                    ..Default::default()
                },
                0,
            );
            assert!(
                unfunded
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
            );
            assert_eq!(
                unfunded
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .active_value,
                0
            );
            assert!(
                !unfunded
                    .entities()
                    .iter()
                    .any(|row| row.active && (row.class, row.model) == (9, 30))
            );
            if tier == 0 {
                // Keep the actually acquired Cave24 holder and an existing
                // Cave24 actor. Pose, aim resources and Castle XP are explicit
                // encounter controls; the Cave12 terrain checks stay separate.
                let mut contact = source.simulation().clone();
                let owner = contact.state.entity_index;
                let position = (0..256_u16)
                    .flat_map(|y| (0..256_u16).map(move |x| Position {
                        x: (x << 8) + 128, y: (y << 8) + 128, z: 0,
                    }))
                    .filter(|position| contact.canonical_terrain().material_mask(*position) != 1)
                    .max_by_key(|position| {
                        i32::from(contact.canonical_terrain().ceiling_height(*position).unwrap())
                            - i32::from(contact.canonical_terrain().ground_height(*position))
                    }).expect("real Cave24 nonwater casting room");
                let floor = contact.canonical_terrain().ground_height(position);
                let roof = contact.canonical_terrain().ceiling_height(position).unwrap();
                assert!(i32::from(roof) - i32::from(floor) > 4096);
                let position = Position { z: floor + (roof - floor) / 2, ..position };
                contact.set_entity_position(owner, position).unwrap();
                let castle = contact.fixture_world_objects_mut().build_castle(position, owner).unwrap();
                assert!(contact.fixture_world_objects_mut().set_castle_mana_prerequisite_for_test(castle, 1_000_000));
                contact.step_outer_turn(PlayerCommand {
                    opcode: 31, argument_1: ui, argument_2: 0, ..Default::default()
                }, 0);
                {
                    let live = &mut contact.session.state.live;
                    live.core.state.target_speed = 0;
                    live.core.state.actual_speed = 0;
                    live.core.state.impulse_x = 0;
                    live.core.state.impulse_y = 0;
                    live.core.state.impulse_z = 0;
                    let parent = &mut live.arena.entities[usize::from(owner)];
                    parent.max_mana = 2_000_000;
                    parent.record[144..148].copy_from_slice(&2_000_000_i32.to_le_bytes());
                    parent.set_mana(500_000);
                    parent.set_mana_regen(0);
                    let parent = parent.clone();
                    live.shared_spells.sync_player_entity_from_authority(&parent);
                    live.shared_spells.player_mana = parent.mana;
                    live.shared_spells.caster.mana = parent.mana;
                    live.shared_spells.sync_typed_spell_parent_caches_from_player_entity();
                    if let Some(fire) = live.core.context.spell_fire.as_mut() {
                        fire.caster.mana = parent.mana;
                    }
                    live.arena.objects.refresh_owner_mana_rows();
                }
                let target = {
                    let live = &contact.session.state.live;
                    live.arena.objects.fireball_collision_targets(&live.arena.entities)
                        .into_iter()
                        .find(|target| {
                            matches!(target.class, 3 | 5)
                                && target.source_id != owner
                                && live.arena.entities.get(usize::from(target.source_slot))
                                    .is_some_and(|row| row.active && row.control_flags & 0x8010 == 0)
                        })
                        .expect("Cave24 has an admitted ordinary actor")
                };
                {
                    let live = &mut contact.session.state.live;
                    let parent = live.arena.entities[usize::from(owner)].clone();
                    let mut target_position = parent.position;
                    crate::move_entity(&mut target_position, parent.yaw, parent.pitch, 768);
                    target_position.z = parent.position.z.wrapping_add(parent.array_fov())
                        .wrapping_sub(target.vertical_offset);
                    live.arena.entities[usize::from(target.source_slot)].set_position(target_position);
                    crate::world::effects::sync_position(
                        &mut live.arena, &mut live.terrain, target.source_slot,
                        target_position, true, true,
                    ).unwrap();
                    for player in live.shared_spells.players.iter_mut()
                        .chain(live.core.players.iter_mut())
                        .chain(std::iter::once(&mut live.shared_spells.local_player))
                        .filter(|player| player.entity_index == owner)
                    {
                        player.runtime_spell_experience[2] = 12;
                        player.record[172..176].copy_from_slice(&12_i32.to_le_bytes());
                    }
                    live.shared_spells.spell_experience[2] = 12;
                    live.core.context.spell_fire.as_mut().expect("local spell-fire consumer")
                        .spell_experience[2] = 12;
                }
                let before_xp = contact.shared_spells().spell_experience()[25];
                let mut suppressed = contact.clone();
                suppressed.session.state.live.shared_spells.set_mission_rewards(
                    crate::campaign::rewards::MissionRewards::Suppressed,
                );
                let mut unlinked = contact.clone();
                {
                    // This is the same bare sub_6DCA0 constructor used by
                    // Mine's captured CaveIn payload. Its NewEvent word26 is
                    // zero; the Mine caller writes owner and aim, not a holder.
                    let particles = unlinked.session.definition.presentation.particles.clone();
                    let live = &mut unlinked.session.state.live;
                    let parent = live.arena.entities[usize::from(owner)].clone();
                    let mut origin = parent.position;
                    origin.z = origin.z.wrapping_add(parent.array_fov());
                    let slot = super::super::guided_projectile::construct(
                        &mut live.arena, &mut live.terrain, &particles, origin,
                        Some(owner), parent.actual_speed, SOURCE_CONSTRUCTOR,
                    ).unwrap().expect("real bare CaveIn flyer allocation");
                    let flyer = &mut live.arena.entities[usize::from(slot)];
                    assert_eq!(flyer.word_26(), 0, "NewEvent has no source holder");
                    set_owner(flyer, owner);
                    flyer.record[71..73].copy_from_slice(&[10, 89]);
                    flyer.set_yaw(parent.yaw);
                    flyer.set_pitch(parent.pitch);
                }
                for (candidate, expected_xp, expected_castle, cast) in [
                    (&mut contact, before_xp + 1, 7, true),
                    (&mut suppressed, before_xp, 12, true),
                    (&mut unlinked, before_xp, 12, false),
                ] {
                    let assert_pre_award = |candidate: &crate::native_world::Mc2Simulation| {
                        let live = &candidate.session.state.live;
                        assert_eq!(live.shared_spells.spell_experience()[25], before_xp);
                        assert_eq!(live.shared_spells.spell_experience()[2], 12);
                        for player in live.shared_spells.players.iter().chain(live.core.players.iter())
                            .chain(std::iter::once(&live.shared_spells.local_player))
                            .filter(|player| player.entity_index == owner)
                        {
                            assert_eq!(player.runtime_spell_experience[25], before_xp);
                            assert_eq!(player.runtime_spell_experience[2], 12);
                        }
                        let fire = live.core.context.spell_fire.as_ref().unwrap();
                        assert_eq!(fire.spell_experience[25], before_xp);
                        assert_eq!(fire.spell_experience[2], 12);
                    };
                    assert_pre_award(candidate);
                    let mut effect = None;
                    let mut hidden = false;
                    let mut reclaimed = false;
                    let mut collapse_trace = Vec::new();
                    for turn in 0..96 {
                        // Hold the staged source actor in place for the
                        // projectile approach. Model26 otherwise runs its
                        // ground-motion callback before the flyer and moves
                        // the explicitly posed target out of the air.
                        let target_row = &mut candidate.session.state.live.arena.entities
                            [usize::from(target.source_slot)];
                        target_row.set_control_flags(target_row.control_flags | 0x800);
                        // Other ordinary actors may also reach the flyer.
                        // Resolve the actual source hit against the current
                        // collision descriptors and their slot generations.
                        let admitted_actors = {
                            let live = &candidate.session.state.live;
                            live.arena.objects.fireball_collision_targets(&live.arena.entities)
                                .into_iter()
                                .filter(|actor| matches!(actor.class, 3 | 5) && actor.source_id != owner)
                                .map(|actor| (actor.source_slot,
                                    live.arena.slot_generation(actor.source_slot)))
                                .collect::<Vec<_>>()
                        };
                        candidate.step_outer_turn(if turn == 0 && cast {
                            PlayerCommand { flags: 0x10, ..Default::default() }
                        } else { PlayerCommand::default() }, 0);
                        assert!(candidate.dispatch_events().iter().all(|event|
                            !matches!(event, Mc2DispatchEvent::Error { .. })),
                            "CaveIn contact dispatch: {:?}", candidate.dispatch_events());
                        let live = &candidate.session.state.live;
                        if effect.is_none() {
                            effect = live.arena.entities.iter().find(|row|
                                row.active && (row.class, row.model, row.action) == (10, 89, 96)
                                    && row.source_id == owner && row.source_word_96() != 0
                                    && admitted_actors.contains(&(row.source_word_96(),
                                        live.arena.slot_generation(row.source_word_96()))))
                                .map(|row| (row.index, live.arena.slot_generation(row.index)));
                        }
                        if effect.is_none() {
                            assert_eq!(live.shared_spells.spell_experience()[25], before_xp,
                                "turn {turn}, posed actor {}, admitted {admitted_actors:?}, collapse packets {:?}",
                                target.source_slot, live.arena.entities.iter().filter(|row|
                                    row.active && (row.class, row.model) == (10, 89))
                                    .map(|row| (row.index, row.source_id, row.source_word_96(), row.action))
                                    .collect::<Vec<_>>());
                            assert_pre_award(candidate);
                        }
                        if let Some((slot, generation)) = effect {
                            let row = &live.arena.entities[usize::from(slot)];
                            let same = live.arena.slot_generation(slot) == generation;
                            hidden |= same && row.active && row.drawing_disabled();
                            reclaimed |= !same || live.arena.free_source_slots().contains(&slot);
                        }
                        if turn < 12 || effect.is_some() || turn == 95 {
                            collapse_trace.push((turn, live.arena.entities.iter().filter(|row|
                                row.active && ((row.class, row.model) == (9, 30) || (row.class, row.model) == (10, 89)))
                                .map(|row| (row.index, row.class, row.model, row.action, row.source_id,
                                    row.source_word_96(), row.life, row.drawing_disabled(), row.position))
                                .collect::<Vec<_>>()));
                        }
                        if reclaimed { break; }
                    }
                    assert!(effect.is_some() && hidden && reclaimed,
                        "actual actor contact creates and naturally reclaims the collapse: cast={cast}, expected_xp={expected_xp}, target=({},{},{},{:?}), effect={effect:?}, hidden={hidden}, reclaimed={reclaimed}, trace={collapse_trace:?}", target.source_slot, target.class, target.model, target.position);
                    let live = &candidate.session.state.live;
                    assert_eq!(live.shared_spells.spell_experience()[25], expected_xp);
                    assert_eq!(live.shared_spells.spell_experience()[2], expected_castle);
                    for player in live.shared_spells.players.iter().chain(live.core.players.iter())
                        .chain(std::iter::once(&live.shared_spells.local_player))
                        .filter(|player| player.entity_index == owner)
                    {
                        assert_eq!(player.runtime_spell_experience[25], expected_xp);
                        assert_eq!(player.runtime_spell_experience[2], expected_castle);
                    }
                    let fire = live.core.context.spell_fire.as_ref().unwrap();
                    assert_eq!(fire.spell_experience[25], expected_xp);
                    assert_eq!(fire.spell_experience[2], expected_castle);
                }
            }
            let mut tracked = [None; 3];
            let mut hidden = [false; 3];
            let mut reclaimed = [false; 3];
            let mut flyer_sprite = false;
            let mut smoke_sprite = false;
            let mut launch_sound = false;
            let mut paid_exactly = false;
            let mut pending_charge_balance = None;
            // Actual maximum flyer life, complete227..1024 wave, maximum
            // Smoke13 life39, hide and following source reclaim boundaries.
            let visits = 8192 / 384 + (1024 - 227) / 22 + 1 + 39 + 3;
            for turn in 0..visits {
                simulation.step_outer_turn(
                    if turn == 0 {
                        PlayerCommand {
                            flags: 0x10,
                            ..Default::default()
                        }
                    } else {
                        PlayerCommand::default()
                    },
                    0,
                );
                uncast.step_outer_turn(PlayerCommand::default(), 0);
                assert!(
                    uncast
                        .dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "uncast: {:?}",
                    uncast.dispatch_events()
                );
                assert!(
                    simulation
                        .dispatch_events()
                        .iter()
                        .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                    "tier{tier}: {:?}",
                    simulation.dispatch_events()
                );
                // 68DE0 writes the exact negative cost; 5426 consumes that
                // accumulator on the player's next numeric visit, then
                // prepares ordinary regeneration again. Later balances
                // include the complete effect/smoke lifetime's regeneration.
                if turn == 0 {
                    let player = simulation.shared_spells().player_entity();
                    if holder < owner {
                        assert_eq!(
                            player.mana,
                            mana - profile.max_mana,
                            "earlier holder charges this pass's actual player visit"
                        );
                        paid_exactly = true;
                    } else {
                        assert_eq!(
                            player.mana_regen, -profile.max_mana,
                            "later holder publishes exact cost for the following player visit"
                        );
                        pending_charge_balance = Some(player.mana);
                    }
                } else if turn == 1
                    && let Some(balance) = pending_charge_balance
                {
                    assert_eq!(
                        simulation.shared_spells().player_entity().mana,
                        balance - profile.max_mana,
                        "following scheduled player consumes the complete exact source cost"
                    );
                    paid_exactly = true;
                }
                let live = &simulation.session.state.live;
                for row in live
                    .arena
                    .entities
                    .iter()
                    .filter(|row| row.active && row.source_id == owner)
                {
                    let stage = match (row.class, row.model, row.action) {
                        (9, 30, 31) => Some(0),
                        (10, 89, 96) => Some(1),
                        _ => None,
                    };
                    if let Some(stage) = stage {
                        let tile = live.arena.map_chains.tile_of(row.index);
                        assert_eq!(
                            live.terrain.planes().entity_indices[usize::from(tile)],
                            live.arena.map_chains.tile_head(tile) as i16,
                            "ordinary CaveIn producer/movement publishes its current terrain head"
                        );
                        tracked[stage]
                            .get_or_insert((row.index, live.arena.slot_generation(row.index)));
                        if stage == 0 {
                            assert_eq!(row.particle_parameter_index, Some(211));
                            assert_eq!(row.record[74], tier);
                            assert_eq!(
                                row.subspell_index,
                                if tier == 0 {
                                    profile.subspell_index
                                } else {
                                    profile.subspell_index / u16::from(tier)
                                }
                            );
                        } else {
                            assert_eq!(row.max_life, i32::from(tier));
                        }
                        hidden[stage] |= row.drawing_disabled();
                    }
                }
                for smoke in live.arena.objects.model59_smoke_children().iter() {
                    let incarnation = (
                        smoke.source_entity_index,
                        live.arena.slot_generation(smoke.source_entity_index),
                    );
                    // 311E0 writes512 at birth; 32160 reduces it on each
                    // early visit. Follow the same physical incarnation
                    // through that source drift and its later terminal hide.
                    if smoke.max_speed == 512 {
                        tracked[2].get_or_insert(incarnation);
                    }
                    if tracked[2] == Some(incarnation) {
                        assert_eq!(
                            smoke.max_speed,
                            (512 - 52 * smoke.dword_0x10.clamp(0, 15)).max(30) as i16
                        );
                        hidden[2] |= !smoke.drawing_enabled;
                    }
                }
                for (stage, tracked) in tracked.iter().enumerate() {
                    if let Some((slot, generation)) = tracked {
                        reclaimed[stage] |= live.arena.slot_generation(*slot) != *generation
                            || live.arena.free_source_slots().contains(slot);
                    }
                }
                let presentations = simulation.campaign_entity_presentations(0).unwrap();
                flyer_sprite |= presentations
                    .iter()
                    .any(|row| row.source_id == owner && row.render_parameter_index == 211);
                if let Some((slot, _)) = tracked[2] {
                    smoke_sprite |= presentations
                        .iter()
                        .any(|row| row.entity_index == slot && row.render_parameter_index == 67);
                }
                launch_sound |= live.core.effect_journal.records().iter().any(|record| matches!(record.effect,
                    crate::campaign::journal::CampaignEffect::Flight(crate::FlightEvent::PrepareSound {
                        sound_id: 15, entity_index, .. }) if entity_index == owner));
                if reclaimed.iter().all(|done| *done)
                    && simulation
                        .shared_spells()
                        .pickup(holder)
                        .unwrap()
                        .active_value
                        == 0
                {
                    break;
                }
            }
            assert!(
                tracked.iter().all(Option::is_some),
                "tier{tier} real9/30→10/89→Smoke13: {tracked:?}"
            );
            assert!(
                hidden.iter().all(|seen| *seen),
                "tier{tier} natural retained hides: {hidden:?}"
            );
            assert!(
                reclaimed.iter().all(|done| *done),
                "tier{tier} following owning reclaim: {reclaimed:?}"
            );
            assert!(flyer_sprite && smoke_sprite && launch_sound);
            assert_eq!(
                simulation
                    .shared_spells()
                    .pickup(holder)
                    .unwrap()
                    .active_value,
                0
            );
            assert!(
                paid_exactly,
                "actual scheduled player consumes the exact source charge"
            );
            let after = simulation.canonical_terrain().planes();
            let changed = after
                .secondary_heights
                .iter()
                .enumerate()
                .find(|(index, height)| {
                    **height != before.secondary_heights[*index]
                        && **height != uncast.canonical_terrain().planes().secondary_heights[*index]
                })
                .map(|(index, _)| index)
                .expect("actual collapse changes roof beyond the uncast ordinary control");
            let probe = Position {
                x: ((changed & 255) as u16) << 8,
                y: ((changed >> 8) as u16) << 8,
                z: 0,
            };
            let collision: &dyn FlightWorld = simulation.canonical_terrain();
            assert_eq!(
                collision.ceiling_height(probe),
                Some(crate::mc2_terrain::interpolate_cave(
                    &after.secondary_heights,
                    probe.x,
                    probe.y
                ) as i16)
            );
            assert_ne!(
                collision.ceiling_height(probe),
                uncast.canonical_terrain().ceiling_height(probe)
            );
            assert_ne!(after.ground_heights, before.ground_heights);

            let mut day =
                CampaignSession::open(packages.join("level2"), CampaignSelection::LEVEL2).unwrap();
            day.rebuild_for_spell_carry(&learned, Some(25)).unwrap();
            let outside = day.simulation_mut();
            assert_ne!(outside.canonical_terrain().map_type(), MapType::Cave);
            let owner = outside.state.entity_index;
            let castle_position = outside.state.position;
            let castle = outside
                .fixture_world_objects_mut()
                .build_castle(castle_position, owner)
                .unwrap();
            assert!(
                outside
                    .fixture_world_objects_mut()
                    .set_castle_mana_prerequisite_for_test(castle, 1_000_000)
            );
            outside.step_outer_turn(
                PlayerCommand {
                    opcode: 31,
                    argument_1: ui,
                    argument_2: tier as i8,
                    ..Default::default()
                },
                0,
            );
            {
                let live = &mut outside.session.state.live;
                let parent = &mut live.arena.entities[usize::from(owner)];
                parent.max_mana = 2_000_000;
                parent.record[144..148].copy_from_slice(&2_000_000_i32.to_le_bytes());
                parent.set_mana(500_000);
                parent.set_mana_regen(0);
                let parent = parent.clone();
                live.shared_spells
                    .sync_player_entity_from_authority(&parent);
                live.shared_spells.player_mana = parent.mana;
                live.shared_spells.caster.mana = parent.mana;
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = parent.mana;
                }
                let free = live.arena.free_slot_count();
                assert!(
                    construct_effect(&mut live.arena, &mut live.terrain, position, tier)
                        .unwrap()
                        .is_none()
                );
                assert_eq!(
                    live.arena.free_slot_count(),
                    free,
                    "non-Cave null consumes no allocation"
                );
            }
            let holder = outside.shared_spells().local_player().enabled_spell_holders[25];
            let timer = u16::from_le_bytes(
                outside.shared_spells().pickup(holder).unwrap().record[58..60]
                    .try_into()
                    .unwrap(),
            );
            let mut outside_uncast = outside.clone();
            outside.step_outer_turn(
                PlayerCommand {
                    flags: 0x10,
                    ..Default::default()
                },
                0,
            );
            outside_uncast.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                outside
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
            );
            assert_eq!(
                outside.shared_spells().pickup(holder).unwrap().active_value,
                profile.word_0x30 as i16
            );
            assert_eq!(
                u16::from_le_bytes(
                    outside.shared_spells().pickup(holder).unwrap().record[58..60]
                        .try_into()
                        .unwrap()
                ),
                timer.saturating_sub(1),
                "non-Cave still visits the separate word36 timer"
            );
            outside.step_outer_turn(PlayerCommand::default(), 0);
            outside_uncast.step_outer_turn(PlayerCommand::default(), 0);
            assert_eq!(
                outside.shared_spells().pickup(holder).unwrap().active_value,
                profile.word_0x30 as i16,
                "non-Cave does not decrement the active holder"
            );
            assert!(
                !outside
                    .entities()
                    .iter()
                    .any(|row| row.active && matches!((row.class, row.model), (9, 30) | (10, 89)))
            );
            assert_eq!(
                outside.shared_spells().player_entity().mana,
                outside_uncast.shared_spells().player_entity().mana,
                "non-Cave cast leaves actual ordinary mana balance identical to uncast visits"
            );
            assert_eq!(
                outside.entities()[usize::from(owner)].mana_regen,
                outside_uncast.entities()[usize::from(owner)].mana_regen,
                "non-Cave applies no debit to ordinary source regeneration"
            );
        }
    }

    #[test]
    fn owner_cavein_semantic_command_collapses_the_ordinary_cave_world() {
        use crate::{
            campaign::backend::{
                Mc2CampaignAdapter, Mc2CampaignBackend, Mc2CampaignInputs,
                Mc2RuntimePackageResolver, load_mc2_campaign,
            },
            game_definition::{DefinitionErrorCode, SemanticId, default_catalog},
            game_session::{GameCommand, GameSession, SessionGuard},
            level_definition::SpellKind,
        };

        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/mc-bhq6-ordinary-20261025-zclu5fjj/level12");
        let definition = load_mc2_campaign(&root, &default_catalog().unwrap())
            .expect("the real Cave12 package must pass ordinary semantic admission");
        assert!(definition.runtime_flow().is_some(),
            "ordinary Cave definitions carry the canonical semantic runtime flow");
        let Err(error) = Mc2RuntimePackageResolver::load([Mc2CampaignInputs::new(&root)]) else {
            panic!("an isolated Cave mission cannot substitute for a complete campaign flow");
        };
        assert_eq!(error.code, DefinitionErrorCode::InvalidSchema);
        assert_eq!(error.path_or_id, "mc2_campaign.runtime_catalog");
        let mut game = GameSession::open(
            &Mc2CampaignAdapter,
            std::sync::Arc::new(definition),
            25,
            Mc2CampaignInputs::new(root),
        )
        .unwrap();
        // Use the ordinary cross-mission spell carrier. Do not transplant a
        // Cave heightmap or change the selected package's environment.
        game.backend_mut()
            .install_semantic_spell_carry_for_test(
                vec![SpellKind::Castle, SpellKind::CaveIn],
                Some(SpellKind::CaveIn),
            )
            .unwrap();
        let compatibility = game.backend_mut().compatibility_campaign_mut_for_test();
        let session = compatibility.simulation_mut();
        assert_eq!(session.canonical_terrain().map_type, MapType::Cave);
        // Stage resources and casting clearance only; keep the source mana,
        // castle admission, constructor, command and lifetime paths intact.
        let position = (0..256_u16)
            .flat_map(|y| {
                (0..256_u16).map(move |x| Position {
                    x: (x << 8) + 128,
                    y: (y << 8) + 128,
                    z: 0,
                })
            })
            .max_by_key(|position| {
                i32::from(
                    session
                        .canonical_terrain()
                        .ceiling_height(*position)
                        .unwrap(),
                ) - i32::from(session.canonical_terrain().ground_height(*position))
            })
            .unwrap();
        let floor = session.canonical_terrain().ground_height(position);
        let ceiling = session
            .canonical_terrain()
            .ceiling_height(position)
            .unwrap();
        assert!(ceiling - floor > 4096, "real Cave12 has casting clearance");
        let position = Position {
            z: floor + (ceiling - floor) / 2,
            ..position
        };
        let owner = session.session.state.live.core.state.entity_index;
        session.set_entity_position(owner, position).unwrap();
        {
            let live = &mut session.session.state.live;
            live.core.state.target_speed = 0;
            live.core.state.actual_speed = 0;
            let mut player = live.shared_spells.player_entity.clone();
            player.set_mana(500_000);
            player.max_mana = 500_000;
            player.record[144..148].copy_from_slice(&500_000_i32.to_le_bytes());
            live.shared_spells
                .sync_player_entity_from_authority(&player);
            live.shared_spells.player_mana = player.mana;
            live.shared_spells.caster.mana = player.mana;
            live.arena.entities[usize::from(owner)] = player;
        }
        let castle = session.fixture_world_objects_mut().build_castle(position, owner).unwrap();
        assert!(
            session
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, 300_000)
        );
        let before = session
            .canonical_terrain()
            .planes()
            .secondary_heights
            .clone();
        let mana = session.shared_spells().player_entity().mana;
        let guard = |game: &GameSession<Mc2CampaignBackend>| {
            let id = game.identity();
            SessionGuard {
                session_id: id.session_id,
                generation: id.generation,
                expected_tick: id.tick,
            }
        };
        let spell = SemanticId::parse("spell.cave_in").unwrap();
        assert!(
            game.snapshot()
                .value
                .player_spells
                .iter()
                .any(|row| row.id == spell && row.acquired)
        );
        game.step(
            guard(&game),
            GameCommand {
                select_spell: Some(spell),
                cast_selected: true,
                ..GameCommand::default()
            },
        )
        .unwrap();
        let mut effect = None;
        let mut hidden = false;
        for _ in 0..96 {
            let session = game.backend().compatibility_campaign().simulation();
            for row in session
                .entities()
                .iter()
                .filter(|row| row.active && row.class == 10 && row.model == 89)
            {
                effect = Some(row.index);
                hidden |= row.drawing_disabled();
            }
            if hidden && effect.is_some_and(|slot| !session.entities()[usize::from(slot)].active) {
                break;
            }
            game.step(guard(&game), GameCommand::default()).unwrap();
        }
        let session = game.backend().compatibility_campaign().simulation();
        let slot = effect.expect("semantic CaveIn cast delivers the source collapse");
        assert!(hidden && !session.entities()[usize::from(slot)].active);
        assert_ne!(
            session.canonical_terrain().planes().secondary_heights,
            before
        );
        assert!(session.shared_spells().player_entity().mana < mana);
    }

    #[test]
    fn owner_cavein_pickup_cast_collapses_live_planes_and_uses_following_pass_reclaim() {
        let private = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private");
        let package = private.join("generated/mc-bhq6-ordinary-20261024-b/level24");
        let authored = crate::mission_content::authored_feature::parse_authored_features(
            &std::fs::read(package.join("authored-level.bin"))
                .expect("genuine Cave24 authored data"),
        )
        .unwrap();
        let feature = authored[448];
        assert_eq!(
            (feature.kind, feature.subtype, feature.stage_tag),
            (15, 25, 1)
        );
        let source =
            std::fs::read(private.join("remc2-native-runtime/CD_Files/DATA/SPELLS.DAT")).unwrap();
        for tier in 0..3_u8 {
            let offset = 25 * 80 + 2 + usize::from(tier) * 26;
            let row = &source[offset..offset + 26];
            let profile = crate::spell_activation::spell_tier_profile(25, tier).unwrap();
            let dword = |i| i32::from_le_bytes(row[i..i + 4].try_into().unwrap());
            assert_eq!(
                (
                    profile.subspell_index,
                    profile.max_mana,
                    profile.mana_regen,
                    profile.word_0x30
                ),
                (
                    dword(0) as u16,
                    dword(4),
                    dword(8),
                    u16::from_le_bytes([row[22], row[23]])
                )
            );
            assert_eq!(row[24], tier, "actual source radius mode");
        }
        // Direct real-family execution, using the qualified numeric arena and
        // exact Cave24 geometry/feature. This is not a full Mission24 claim.
        let inspection =
            NativeWorld::inspect_level2(crate::native_world::tests::level_two_fixture_path())
                .unwrap();
        let mut session = inspection.level2_reset_session().unwrap();
        session.select_campaign_entry_stage();
        {
            let live = &mut session.session.state.live;
            let free = live.arena.free_slot_count();
            assert!(
                construct_effect(&mut live.arena, &mut live.terrain, Position::default(), 0)
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                live.arena.free_slot_count(),
                free,
                "non-Cave null constructor consumes no slot"
            );
        }
        std::sync::Arc::make_mut(&mut session.session.definition).profile =
            crate::FlightProfile::CAVE;
        let planes = crate::native_world::parse_terrain(
            &std::fs::read(package.join("terrain-post-features.bin")).unwrap(),
        )
        .unwrap();
        let (slot, owner, start) = {
            let live = &mut session.session.state.live;
            live.terrain.map_type = MapType::Cave;
            live.terrain.planes.terrain_types = planes.terrain_types;
            live.terrain.planes.ground_heights = planes.ground_heights;
            live.terrain.planes.shading = planes.shading;
            live.terrain.planes.angles = planes.angles;
            live.terrain.planes.secondary_heights = planes.secondary_heights;
            let slot = live
                .shared_spells
                .materialize_authored_spell_pickup(
                    &mut live.arena,
                    feature,
                    &live.terrain,
                    &session.session.definition.presentation.particles,
                )
                .unwrap()
                .unwrap();
            let mut start = live.shared_spells.pickup(slot).unwrap().position;
            start.z = start.z.wrapping_add(100);
            let owner = live.core.state.entity_index;
            live.core.state.position = start;
            live.core.state.target_speed = 0;
            live.core.state.actual_speed = 0;
            let mut player = live.shared_spells.player_entity.clone();
            player.set_position(start);
            player.set_mana(500_000);
            player.max_mana = 500_000;
            player.record[144..148].copy_from_slice(&500_000_i32.to_le_bytes());
            live.shared_spells
                .sync_player_entity_from_authority(&player);
            live.shared_spells.caster.mana = player.mana;
            live.shared_spells.player_mana = player.mana;
            live.arena.entities[usize::from(owner)] = player;
            live.arena
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: owner,
                    active: true,
                    x: start.x,
                    y: start.y,
                })
                .unwrap();
            (slot, owner, start)
        };
        let castle = session.fixture_world_objects_mut().build_castle(start, owner).unwrap();
        assert!(
            session
                .fixture_world_objects_mut()
                .set_castle_mana_prerequisite_for_test(castle, 300_000)
        );
        let no_errors = |session: &crate::native_world::Mc2Simulation| {
            let errors = session
                .dispatch_events()
                .iter()
                .filter(|e| matches!(e, Mc2DispatchEvent::Error { .. }))
                .collect::<Vec<_>>();
            assert!(errors.is_empty(), "{errors:?}");
        };
        for _ in 0..16 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            no_errors(&session);
            if session.shared_spells().players()[0].enabled_spell_holders[25] == slot {
                break;
            }
        }
        assert_eq!(
            session.shared_spells().players()[0].enabled_spell_holders[25],
            slot
        );
        {
            // Actual Cave24 room with seven open tiles of clearance. The
            // pickup alcove can deliver into its ceiling within one outer
            // turn; cast in real open air to observe a visible flyer too.
            let live = &mut session.session.state.live;
            let mut position = Position {
                x: (162 << 8) + 128,
                y: (93 << 8) + 128,
                z: 0,
            };
            let floor = live.terrain.ground_height(position);
            let ceiling = live.terrain.ceiling_height(position).unwrap();
            assert!(ceiling - floor > 4096, "actual room has casting clearance");
            position.z = floor + (ceiling - floor) / 2;
            live.core.state.position = position;
            let mut player = live.shared_spells.player_entity.clone();
            player.set_position(position);
            live.shared_spells
                .sync_player_entity_from_authority(&player);
            live.arena.entities[usize::from(owner)] = player;
            live.arena
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: owner,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .unwrap();
        }
        let before = session.canonical_terrain().planes().clone();
        let mana = session.shared_spells().player_entity.mana;
        {
            // Exercise the actual failed NewEvent branch through ordinary
            // casting. This isolated clone keeps all pool occupants live and
            // nonreplaceable, without changing the positive source scenario.
            let mut exhausted = session.clone();
            let live = &mut exhausted.session.state.live;
            live.arena.objects.exhaust_new_event_capacity_for_test();
            for row in &mut live.arena.entities {
                row.set_control_flags(row.control_flags & !0x20000);
            }
            assert!(
                construct_effect(&mut live.arena, &mut live.terrain, start, 0)
                    .unwrap()
                    .is_none()
            );
            let rng = live.arena.objects.global_rng;
            assert!(live.arena.allocate_smoke13(start).is_none());
            assert_eq!(
                live.arena.objects.global_rng,
                rng.wrapping_mul(9377).wrapping_add(9439),
                "smoke draws the source global stream before failed allocation"
            );
            exhausted.step_outer_turn(
                PlayerCommand {
                    opcode: 6,
                    argument_1: 25,
                    flags: 0x40,
                    ..PlayerCommand::default()
                },
                0,
            );
            for _ in 0..2 {
                exhausted.step_outer_turn(PlayerCommand::default(), 0);
            }
            no_errors(&exhausted);
            assert!(
                !exhausted
                    .entities()
                    .iter()
                    .any(|row| row.active && row.class == 9 && row.model == 30),
                "full nonreplaceable pool refuses the real flyer"
            );
            assert!(
                exhausted.shared_spells().player_entity.mana < mana,
                "failed source allocation still charges ordinary cast"
            );
            let holder = exhausted.shared_spells().pickup(slot).unwrap();
            assert!(
                holder.active_value > 0 && holder.active_value < holder.activation_value as i16,
                "null allocation retains source active countdown"
            );
        }
        session.step_outer_turn(
            PlayerCommand {
                opcode: 6,
                argument_1: 25,
                flags: 0x40,
                ..PlayerCommand::default()
            },
            0,
        );
        no_errors(&session);
        let mut projectile = None;
        let mut effect = None;
        let mut saw_hidden = false;
        let mut saw_smoke = false;
        let mut saw_visible_descriptor = false;
        for _ in 0..96 {
            let arena = &session.session.state.live.arena;
            for smoke in arena
                .model59_smoke_children
                .iter()
                .filter(|row| row.active && row.max_speed == 512)
            {
                let tile = arena.map_chains.tile_of(smoke.source_entity_index);
                assert_eq!(
                    session.canonical_terrain().planes().entity_indices[usize::from(tile)],
                    arena.map_chains.tile_head(tile) as i16,
                    "CaveIn Smoke13 publishes its live terrain cell head"
                );
            }
            saw_smoke |= session
                .session
                .state
                .live
                .arena
                .model59_smoke_children
                .iter()
                .any(|row| row.max_speed == 512);
            for row in session.entities() {
                if row.active && row.class == 9 && row.model == 30 {
                    projectile = Some(row.index);
                    assert_eq!(row.action, 31);
                    assert_eq!(row.particle_parameter_index, Some(211));
                    let dynamic = session
                        .world_objects()
                        .live_arena_slots()
                        .iter()
                        .any(|(slot, _)| *slot == row.index);
                    let sprite = session
                        .campaign_entity_presentations(0)
                        .unwrap()
                        .into_iter()
                        .find(|sprite| sprite.entity_index == row.index);
                    if row.drawing_disabled() {
                        assert!(
                            sprite.is_none(),
                            "hidden source flyer is excluded from presentation"
                        );
                    } else {
                        assert!(
                            !dynamic && row.control_flags & 0x21 == 0,
                            "visible CaveIn source flags={:#x}, dynamic={dynamic}, life={}",
                            row.control_flags,
                            row.life
                        );
                        assert!(
                            sprite
                                .as_ref()
                                .is_some_and(|sprite| sprite.render_parameter_index == 211),
                            "live flyer particle missing: flags={:#x}, dynamic={dynamic}, particle={:?}, life={}",
                            row.control_flags,
                            row.particle_parameter_index,
                            row.life
                        );
                        saw_visible_descriptor = true;
                    }
                }
                if row.active && row.class == 10 && row.model == 89 {
                    effect = Some(row.index);
                    assert_eq!(row.action, 96);
                    saw_hidden |= row.drawing_disabled();
                }
            }
            if saw_hidden && effect.is_some_and(|id| !session.entities()[usize::from(id)].active) {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            no_errors(&session);
        }
        assert!(projectile.is_some(), "normal casting constructs9/30");
        assert!(
            saw_visible_descriptor,
            "ordinary CaveIn cast exposes a real live flyer descriptor"
        );
        let effect = effect.expect("ordinary flyer delivers10/89");
        assert!(
            saw_hidden && !session.entities()[usize::from(effect)].active,
            "source hides then following pass reclaims"
        );
        assert_ne!(
            session.canonical_terrain().planes().secondary_heights,
            before.secondary_heights,
            "actual CaveIn changes live second plane"
        );
        assert_ne!(
            session.canonical_terrain().planes().ground_heights,
            before.ground_heights,
            "source floor deformation is retained"
        );
        assert!(
            session.shared_spells().player_entity.mana < mana,
            "actual player upkeep consumes source cost"
        );
        assert!(session.session.state.live.core.effect_journal.records().iter().any(|record|matches!(record.effect,crate::campaign::journal::CampaignEffect::Flight(crate::FlightEvent::PrepareSound { sound_id:15,entity_index,.. }) if entity_index == owner)));
        assert!(saw_smoke, "source smoke ring is constructed");
        let changed = before
            .secondary_heights
            .iter()
            .zip(
                session
                    .canonical_terrain()
                    .planes()
                    .secondary_heights
                    .iter(),
            )
            .position(|(a, b)| a != b)
            .unwrap();
        let probe = Position {
            x: ((changed & 255) as u16) << 8,
            y: ((changed >> 8) as u16) << 8,
            z: 0,
        };
        assert_eq!(
            session.canonical_terrain().ceiling_height(probe),
            Some(crate::mc2_terrain::interpolate_cave(
                &session.canonical_terrain().planes().secondary_heights,
                probe.x,
                probe.y
            ) as i16)
        );
        assert_ne!(
            session.canonical_terrain().ceiling_height(probe),
            Some(crate::mc2_terrain::interpolate_cave(
                &before.secondary_heights,
                probe.x,
                probe.y
            ) as i16),
            "real ceiling consumer observes changed geometry"
        );
    }
}
