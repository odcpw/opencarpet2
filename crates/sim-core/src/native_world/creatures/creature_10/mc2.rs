//! Source-row constructor and lossless MC2 adapter for class5/model10.

use super::{
    Actor, Effects, Frame, SOURCE_DESCRIPTOR, SOURCE_FEATURE_MASK, SOURCE_INITIAL_ACTION,
    PlayerPressureEffect, SOURCE_INITIAL_MANA, SOURCE_MODEL, SOURCE_PARTICLE,
    SummonKind,
};
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{EntitySnapshot, ParticleParameter, RuntimeSnapshot, SessionTerrain};
use crate::{FlightWorld, Position};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EncounterAction {
    Approach(u8),
    Refresh,
    KillCreatures { player: u16 },
    Pressure(PlayerPressureEffect),
    Sound { site: SoundSite, emitter: SoundEmitter, sample: u8 },
    ReadPlayer { slot: u16 },
    ReadPlayerId { slot: u16 },
    ClearFootprint { position: Position, width: u8, height: u8, owner: u16 },
    PlayerFeedback { slot: u16 },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SoundSite { Attack, Pressure, Approach, DeathRumble, DeathPeriodic }

/// Resolve the addressed source at the call, including source ID zero.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SoundEmitter { Slot(u16), CurrentSourceId(u16) }

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EncounterResponse { Done, PlayerPose { position: Position, yaw: i16 }, PlayerId(u16) }

type ApplyEncounterAction<'a> =
    dyn FnMut(&mut SourceArena, &mut SessionTerrain, &mut RuntimeSnapshot, EncounterAction)
        -> Result<EncounterResponse, String> + 'a;

type ApplyScheduledEncounterAction<'a> =
    dyn FnMut(&mut SourceArena, &mut SessionTerrain, &mut RuntimeSnapshot,
        &mut crate::native_world::CampaignSpellState, EncounterAction)
        -> Result<EncounterResponse, String> + 'a;

fn word(row: &EntitySnapshot, offset: usize) -> u16 {
    u16::from_le_bytes([row.record[offset], row.record[offset + 1]])
}

fn put_word(row: &mut EntitySnapshot, offset: usize, value: u16) {
    row.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn particle_animation_limit(particles: &[ParticleParameter]) -> Result<u8, String> {
    particles
        .get(usize::from(SOURCE_PARTICLE))
        .ok_or_else(|| "final encounter requires retained particle341".to_owned())?
        .animation_limit()
        .ok_or_else(|| "final encounter particle341 has invalid animation mode".to_owned())
}

pub(crate) fn load(row: &EntitySnapshot) -> Option<Actor> {
    (row.active && row.class == 5 && row.model == SOURCE_MODEL && row.record.len() >= 176).then(
        || Actor {
            slot: row.index,
            source_id: row.source_id,
            action: row.action,
            // byte_0x46_70 is four bytes into the exported source record.
            phase: row.record[74],
            flags: row.control_flags,
            damage_enabled: row.record[61] != 0,
            position: row.position,
            rng: row.entity_rng,
            yaw: row.yaw,
            roll: word(row, 36) as i16,
            life: row.life,
            max_life: row.max_life,
            timer: row.source_dword_10(),
            attack_remaining: word(row, 40),
            source_animation: word(row, 48),
            subspell_index: row.subspell_index,
            summon_mode: row.record[71],
            summon_variant: row.record[72],
            summon_angle_step: word(row, 78),
            target: word(row, 154),
            visual: word(row, 94),
            animation_frame: row.record[96],
            animation_limit: row.record[97],
            current_attacker: word(row, 42),
            pending_damage: i32::from_le_bytes(
                row.record[98..102].try_into().expect("fixed entity record"),
            ),
            pending_attacker: word(row, 102),
            source_counter: row.record[66],
        },
    )
}

fn store(row: &mut EntitySnapshot, actor: Actor) {
    row.set_source_action(actor.action);
    row.set_control_flags(actor.flags);
    row.set_position(actor.position);
    row.set_entity_rng(actor.rng);
    row.set_yaw(actor.yaw);
    row.set_source_roll(actor.roll);
    row.set_life(actor.life);
    row.set_source_dword_10(actor.timer);
    row.record[40..42].copy_from_slice(&actor.attack_remaining.to_le_bytes());
    put_word(row, 48, actor.source_animation);
    row.set_subspell_index(actor.subspell_index);
    row.set_source_byte_46(actor.phase);
    row.record[71] = actor.summon_mode;
    row.record[72] = actor.summon_variant;
    put_word(row, 78, actor.summon_angle_step);
    put_word(row, 154, actor.target);
    put_word(row, 94, actor.visual);
    row.particle_parameter_index = Some(actor.visual);
    row.record[96] = actor.animation_frame;
    row.record[97] = actor.animation_limit;
    put_word(row, 42, actor.current_attacker);
    row.record[98..102].copy_from_slice(&actor.pending_damage.to_le_bytes());
    put_word(row, 102, actor.pending_attacker);
    row.set_phase(actor.source_counter);
}

fn materialize_source_effects(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    effects: &mut Effects,
    player_slot: u16,
    apply_world: &mut ApplyEncounterAction<'_>,
) -> Result<(), String> {
    for request in effects.source_effects.drain(..) {
        match (request.source_type, request.source_subtype) {
            (10, 17) => {
                let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
                    continue;
                };
                arena.objects.initialize_authored_model17(slot, u16::MAX, request.position);
                let EncounterResponse::PlayerId(owner) = apply_world(
                    arena, terrain, runtime, EncounterAction::ReadPlayerId { slot: player_slot },
                )? else {
                    return Err("final encounter death Meteor lost its current player ID".to_owned());
                };
                let source = arena.objects.authored_model17.iter_mut()
                    .find(|row| row.active && row.source_entity_index == slot)
                    .ok_or("final encounter death Meteor lost its current carrier")?;
                source.position.z = 0;
                source.max_life = 70;
                source.entity_id = owner;
                source.life = 70;
                let position = source.position;
                arena.objects.source_owner.insert(slot, owner);
                crate::world::effects::sync_position(
                    arena,
                    terrain,
                    slot,
                    position,
                    true,
                    false,
                )?;
            }
            (10, 9) => {
                effects.final_death_reward_slot =
                    super::death_reward::materialize_boss_death_reward(
                        arena,
                        terrain,
                        runtime,
                        &mut effects.final_death_reward_pending,
                        request.position,
                        |arena, terrain, runtime| {
                            match apply_world(arena, terrain, runtime,
                                EncounterAction::ReadPlayerId { slot: player_slot })? {
                                EncounterResponse::PlayerId(owner) => Ok(owner),
                                _ => Err("final encounter death Volcano lost its current player ID".to_owned()),
                            }
                        },
                    )?;
                // Source phase15 consumes its single constructor attempt even
                // when the arena returns None; it clears word36548 and hides
                // the boss unconditionally after this call.
                effects.final_death_reward_pending = false;
                effects.final_death_reward_attempted = true;
                if effects.final_death_reward_slot.is_none() {
                    continue;
                }
            }
            selector => {
                return Err(format!(
                    "unsupported final encounter source effect{selector:?}"
                ));
            }
        }
    }
    Ok(())
}

/// Materialize the model21 StageVar child through its canonical family
/// constructor.
fn materialize_model21_summon(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    request: super::SummonRequest,
) -> Result<Option<u8>, String> {
    if !matches!(
        (request.source_type, request.source_subtype, request.action),
        (5, 0, 175)
    ) {
        return Err("final encounter model21 request has an invalid source selector".to_owned());
    }
    let parent_slot = request
        .parent_slot
        .ok_or("final encounter model21 request has no boss parent slot")?;
    let player_slot = request
        .target_player_slot
        .ok_or("final encounter model21 request has no player target slot")?;
    let parent = arena
        .entities
        .get(usize::from(parent_slot))
        .filter(|row| row.active && row.class == 5 && row.model == SOURCE_MODEL)
        .ok_or_else(|| format!("final encounter model21 parent slot{parent_slot} is absent"))?;
    if parent.source_id != request.owner {
        return Err("final encounter model21 owner differs from its boss parent".to_owned());
    }
    let parent_handle = arena
        .handle(parent_slot)
        .ok_or("final encounter model21 parent lost its source generation")?;

    let Some(slot) = crate::native_world::creatures::creature_21::mc2::allocate_summoned(
        arena,
        runtime,
        terrain,
        particles,
        request.position,
        parent_slot,
        player_slot,
        request.yaw.ok_or("final encounter model21 request lacks its captured launch yaw")?,
    )?
    else {
        return Ok(None);
    };

    let row = arena
        .entities
        .get_mut(usize::from(slot))
        .filter(|row| row.active && row.class == 5 && row.model == 21)
        .ok_or_else(|| format!("final encounter model21 constructor lost slot{slot}"))?;
    row.set_source_action(request.action);
    if let Some(stage) = request.source_stage_variable {
        row.record[77] = stage;
    }
    if let Some(timer) = request.source_timer {
        row.record[50..52].copy_from_slice(&timer.to_le_bytes());
    }
    if let Some(speed) = request.actual_speed {
        row.set_actual_speed(speed);
    }
    if let Some(yaw) = request.yaw {
        row.set_yaw(yaw);
    }
    if let Some(pitch) = request.pitch {
        row.set_pitch(pitch);
    }
    if let Some(roll) = request.roll {
        row.set_source_roll(roll);
    }
    let child_handle = arena
        .handle(slot)
        .ok_or("final encounter model21 child lost its source generation")?;
    if !arena.bind_carried_creature_parent(child_handle, parent_handle) {
        return Err(
            "final encounter model21 could not carry its boss parent generation".to_owned(),
        );
    }
    Ok(request.success_sound)
}

fn summon_parent_and_player(
    arena: &SourceArena,
    request: &super::SummonRequest,
) -> Result<(u16, u16), String> {
    let parent_slot = request
        .parent_slot
        .ok_or("final encounter child request has no boss parent slot")?;
    let player_slot = request
        .target_player_slot
        .ok_or("final encounter child request has no player target slot")?;
    let parent = arena
        .entities
        .get(usize::from(parent_slot))
        .filter(|row| row.active && row.class == 5 && row.model == SOURCE_MODEL)
        .ok_or_else(|| format!("final encounter child parent slot{parent_slot} is absent"))?;
    if parent.source_id != request.owner {
        return Err("final encounter child owner differs from its boss parent".to_owned());
    }
    Ok((parent_slot, player_slot))
}

fn validate_stage_child_request(
    request: &super::SummonRequest,
    expected_action: u8,
) -> Result<(u16, u16, u8, u16, i16), String> {
    if !matches!((request.source_type, request.source_subtype), (5, 0))
        || request.action != expected_action
    {
        return Err("final encounter child request has an invalid source selector".to_owned());
    }
    let stage = request
        .source_stage_variable
        .filter(|stage| *stage == 17)
        .ok_or("final encounter child request is missing source StageVar17")?;
    let timer = request
        .source_timer
        .filter(|timer| *timer == 250)
        .ok_or("final encounter child request is missing source lifetime250")?;
    let speed = request
        .actual_speed
        .filter(|speed| *speed == 320)
        .ok_or("final encounter child request is missing source speed320")?;
    let parent_slot = request
        .parent_slot
        .ok_or("final encounter child request has no boss parent slot")?;
    let player_slot = request
        .target_player_slot
        .ok_or("final encounter child request has no player target slot")?;
    Ok((parent_slot, player_slot, stage, timer, speed))
}

fn materialize_model25_summon(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    request: super::SummonRequest,
) -> Result<Option<u8>, String> {
    if request.success_sound != Some(37) {
        return Err("final encounter model25 request has an invalid success sound".to_owned());
    }
    let (parent_slot, player_slot, stage, timer, speed) =
        validate_stage_child_request(&request, 207)?;
    summon_parent_and_player(arena, &request)?;
    let parent_handle = arena
        .handle(parent_slot)
        .ok_or("final encounter model25 parent lost its source generation")?;

    // The boss invokes ordinary sub_4CE00, retaining its3750 mana. Army's
    // zero-mana override belongs only to the spell-ring producer.
    let Some(handle) = crate::native_world::creatures::creature_25::mc2::allocate_source_default(
        arena,
        runtime,
        terrain,
        particles,
        request.position,
    )?
    else {
        return Ok(None);
    };
    let slot = handle.source_slot;
    if !arena.bind_carried_creature_parent(handle, parent_handle) {
        return Err(
            "final encounter model25 could not carry its boss parent generation".to_owned(),
        );
    }
    let row = arena
        .entities
        .get_mut(usize::from(slot))
        .filter(|row| row.active && row.class == 5 && row.model == 25)
        .ok_or_else(|| format!("final encounter model25 constructor lost slot{slot}"))?;
    row.source_id = request.owner;
    row.record[30..32].copy_from_slice(&request.owner.to_le_bytes());
    row.set_source_action(request.action);
    row.record[77] = stage;
    put_word(row, 44, parent_slot);
    put_word(row, 50, timer);
    put_word(row, 154, player_slot);
    row.set_actual_speed(speed);
    if let Some(yaw) = request.yaw {
        row.set_yaw(yaw);
    }
    if let Some(pitch) = request.pitch {
        row.set_pitch(pitch);
    }
    if let Some(roll) = request.roll {
        row.set_source_roll(roll);
    }
    if !arena.bind_raw_creature_origin(
        handle,
        crate::level_definition::CreatureKind::Cymmerian,
        crate::campaign::source_arena::CreatureRootOrigin::CreatureConversion {
            producer_slot: parent_slot,
        },
    ) {
        return Err(format!(
            "final encounter model25 child at slot{slot} lost boss generation origin"
        ));
    }
    Ok(request.success_sound)
}

fn materialize_firefly_summon(
    arena: &mut SourceArena,
    _runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    request: super::SummonRequest,
) -> Result<Option<u8>, String> {
    if request.success_sound != Some(44) {
        return Err("final encounter Firefly request has an invalid success sound".to_owned());
    }
    let (parent_slot, player_slot, stage, timer, speed) =
        validate_stage_child_request(&request, 159)?;
    summon_parent_and_player(arena, &request)?;
    let parent_handle = arena
        .handle(parent_slot)
        .ok_or("final encounter Firefly parent lost its source generation")?;

    // The boss invokes the ordinary Firefly constructor, then applies its
    // own stage and launch fields without the Army's zero-mana override.
    let Some(handle) = crate::native_world::creatures::firefly::allocate_source_default(
        arena,
        terrain,
        particles,
        request.position,
    )?
    else {
        return Ok(None);
    };
    let slot = handle.source_slot;
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|source| source.active && source.source_entity_index == slot && source.model == 19)
        .ok_or_else(|| format!("final encounter Firefly constructor lost slot{slot}"))?;
    source.position = request.position;
    source.action = request.action;
    source.word_0x96_150 = player_slot;
    source.actual_speed = speed;
    if let Some(yaw) = request.yaw {
        source.yaw = yaw;
    }
    if let Some(pitch) = request.pitch {
        source.pitch = pitch;
    }
    if let Some(roll) = request.roll {
        source.roll = roll;
    }
    let state = arena
        .objects
        .authored_fireflies
        .iter_mut()
        .find(|state| state.source_entity_index == slot)
        .ok_or_else(|| format!("final encounter Firefly runtime lost slot{slot}"))?;
    state.parent_entity_index = parent_slot;
    state.parent_generation = parent_handle.generation;
    state.entity_id = request.owner;
    state.word_0x2e = timer;
    state.stage_var1 = 0;
    state.stage_var2 = stage;
    if !arena.bind_dynamic_creature_origin(
        handle,
        crate::level_definition::CreatureKind::Firefly,
        crate::campaign::source_arena::CreatureRootOrigin::CreatureConversion {
            producer_slot: parent_slot,
        },
    ) {
        return Err(format!(
            "final encounter Firefly child at slot{slot} lost boss generation origin"
        ));
    }
    if !arena.bind_carried_creature_parent(handle, parent_handle) {
        return Err(
            "final encounter Firefly could not carry its boss parent generation".to_owned(),
        );
    }
    Ok(request.success_sound)
}

fn materialize_summons(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    boss_slot: u16,
    player_slot: u16,
    effects: &mut Effects,
    apply_world: &mut ApplyEncounterAction<'_>,
) -> Result<(), String> {
    for request in effects.summons.drain(..) {
        let mut projectile_succeeded = false;
        let sound = match request.kind {
            SummonKind::Model21 => {
                materialize_model21_summon(arena, runtime, terrain, particles, request)?
            }
            SummonKind::Model25 => {
                materialize_model25_summon(arena, runtime, terrain, particles, request)?
            }
            SummonKind::Firefly => {
                materialize_firefly_summon(arena, runtime, terrain, particles, request)?
            }
            SummonKind::Dragon => {
                let (parent_slot, player_slot, _, _, _) =
                    validate_stage_child_request(&request, 7)?;
                summon_parent_and_player(arena, &request)?;
                let parent = arena
                    .handle(parent_slot)
                    .ok_or("final encounter Dragon parent lost its arena generation")?;
                crate::native_world::creatures::dragon::allocate_boss_summoned(
                    arena,
                    terrain,
                    request.position,
                    parent,
                    request.owner,
                    player_slot,
                    request.yaw.unwrap_or(0),
                )?
                .and(request.success_sound)
            }
            SummonKind::Class9Projectile { subtype } => {
                use crate::native_world::guided_projectile::boss::{self, Launch, Product};
                let product = match subtype {
                    0 => Product::FinalBossFireball,
                    9 => Product::Lightning,
                    26 => Product::Whirlwind,
                    3 => Product::Meteor,
                    _ => {
                        return Err(format!(
                            "final encounter projectile selector9/{subtype} is invalid"
                        ));
                    }
                };
                let projectile = boss::construct(
                    arena,
                    terrain,
                    particles,
                    Launch {
                        product,
                        position: request.position,
                        owner: request.owner,
                        yaw: request.yaw.unwrap_or(0),
                        pitch: request.pitch.unwrap_or(0),
                        target_class: request.target_player_class.unwrap_or(0),
                        target_model: request.target_player_model.unwrap_or(0),
                        target: 0,
                        damage: request.subspell_index.unwrap_or(0),
                        effect_life: request.action,
                        descriptor: request.descriptor,
                    },
                )?;
                projectile_succeeded = projectile.is_some();
                projectile.and(request.success_sound)
            }
        };
        if projectile_succeeded {
            apply_world(arena, terrain, runtime, EncounterAction::PlayerFeedback { slot: player_slot })?;
        }
        if let Some(sound) = sound {
            // 21AB0 reads the current caller's ID only after successful
            // allocation and post-constructor writes, before the next birth.
            apply_world(arena, terrain, runtime, EncounterAction::Sound {
                site: SoundSite::Attack,
                emitter: SoundEmitter::CurrentSourceId(boss_slot),
                sample: sound,
            })?;
            effects.sounds.push(sound);
        }
    }
    Ok(())
}

/// Return the exact SEARCH.DAT bitmap class sequence consumed by `sub_10130`.
/// AddE7EE0(0, class) walks every bitmap from class zero through class in
/// order. The source loop accepts return value 1 across intermediate bitmap
/// boundaries, but omits the final pair returned with value 2.
fn source_bitmap_class_offsets(class: u8) -> Result<Vec<(i8, i8)>, String> {
    if class > 15 {
        return Err(format!(
            "final encounter SEARCH.DAT class{class} is invalid"
        ));
    }
    let mut offsets = crate::renderable_map_chain::search::source_search_offsets(class);
    offsets.pop();
    Ok(offsets)
}

fn source_tile_center(position: Position) -> (i16, i16) {
    (
        i16::from(((u32::from(position.x) + 128) >> 8) as u8),
        i16::from(((u32::from(position.y) + 128) >> 8) as u8),
    )
}

/// Source `sub_21490`, called once in the phase-0 pass and once on every
/// phase-1 pass. Its completion result is derived from the live source state;
/// it is never supplied as a Frame success flag.
fn approach_step(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    actor: &mut Actor,
    frame: Frame,
    effects: &mut Effects,
    apply_world: &mut ApplyEncounterAction<'_>,
) -> Result<bool, String> {
    let flags = actor.subspell_index;
    let mut continue_mana_effects = true;
    let mut creature_mode = 0;
    let mut close = false;

    if flags & 8 != 0 {
        let (center_x, center_y) = source_tile_center(actor.position);
        if actor.timer < 0 {
            // sub_10130's final return=2 pair is not visited by the source
            // `while (... == 1)` and is therefore absent from this scan.
            let offsets = source_bitmap_class_offsets(7)?;
            let blocked = offsets.into_iter().any(|(dx, dy)| {
                let x = center_x.wrapping_add(i16::from(dx)) as u8;
                let y = center_y.wrapping_add(i16::from(dy)) as u8;
                let tile = usize::from(x) + 256 * usize::from(y);
                terrain.planes().terrain_types[tile] != 0
            });
            if !blocked {
                actor.timer = 70;
                actor.subspell_index = (actor.subspell_index | 4) & !8;
            } else {
                actor.timer = 15;
            }
        } else {
            effects.sounds.push(10);
            apply_world(arena, terrain, runtime, EncounterAction::Sound {
                site: SoundSite::Approach,
                emitter: SoundEmitter::Slot(actor.slot),
                sample: 10,
            })?;
            let class = u8::try_from(15_i32.wrapping_sub(actor.timer))
                .ok()
                .filter(|class| *class <= 15)
                .ok_or_else(|| {
                    format!(
                        "final encounter approach timer{} selects an invalid SEARCH.DAT class",
                        actor.timer
                    )
                })?;
            for (dx, dy) in source_bitmap_class_offsets(class)? {
                let x = center_x.wrapping_add(i16::from(dx));
                let y = center_y.wrapping_add(i16::from(dy));
                let _ = crate::world::terrain::disasters::relative_height(terrain, x, y, -1, false);
            }
            actor.timer = actor.timer.wrapping_sub(1);
        }
    } else if flags & 4 != 0 {
        effects.kill_all_creatures = true;
        apply_world(
            arena,
            terrain,
            runtime,
            EncounterAction::KillCreatures {
                player: frame.player_slot,
            },
        )?;
        let old_timer = actor.timer;
        actor.timer = actor.timer.wrapping_sub(1);
        if old_timer < 17 {
            if old_timer == 0 {
                actor.subspell_index = (actor.subspell_index | 0x10) & !4;
                actor.timer = 1;
                actor.flags &= !1;
            } else if old_timer == 1 {
                creature_mode = 3;
            }
        } else if old_timer == 17 {
            creature_mode = 2;
        } else if old_timer == 35 {
            creature_mode = 1;
        } else if old_timer == 70 {
            effects.clear_stage_variable_count = true;
        }
    } else if flags & 0x10 != 0 {
        if actor.timer == 1 {
            actor.timer = 0;
            actor.subspell_index &= !0x40;
        } else if flags & 0x40 != 0 {
            if crate::native_world::wrapping_target_distance(
                frame.player_position,
                actor.position,
            ) >= 0x0a00
            {
                actor.subspell_index &= !0x40;
            } else {
                actor.timer = 30;
                actor.subspell_index = (actor.subspell_index | 0x20) & !0x10;
                actor.flags &= !0x0080_0000;
            }
        }
    } else if flags & 0x20 != 0 {
        if actor.timer >= 600 {
            continue_mana_effects = false;
        }
        actor.timer = actor.timer.wrapping_add(30);
        if actor.timer >= 1200 {
            actor.timer = 1200;
            actor.subspell_index &= !0x20;
        }
        let progress = i16::try_from(actor.timer)
            .map_err(|_| "final encounter progress exceeds its source word".to_owned())?;
        let bytes = runtime
            .bytes
            .get_mut(0x87a..0x87c)
            .ok_or_else(|| "final encounter progress word0x87a is absent".to_owned())?;
        bytes.copy_from_slice(&progress.to_le_bytes());
    } else {
        // sub_21490's close result is true only in the no-mode branch.
        close = true;
    }

    if creature_mode != 0 {
        // Source v29 mutates only the frozen dword38523 chain (class10
        // models39/40/57). The world owner consumes this exact-list intent;
        // neither the player nor the boss is part of that chain.
        effects.approach_creature_mode = Some(creature_mode);
        apply_world(arena, terrain, runtime, EncounterAction::Approach(creature_mode))?;
    }

    if continue_mana_effects {
        actor.attack_remaining = actor.attack_remaining.wrapping_add(96) & 0x07ff;
        for index in 0..4_u16 {
            let heading = actor.attack_remaining.wrapping_add(index * 512) & 0x07ff;
            let mut position = actor.position;
            crate::move_entity(&mut position, heading as i16, 0, 192);
            let Some(slot) = arena
                .objects
                .allocate_model13_spawned_child(0, 0, position, 0)
            else {
                continue;
            };
            actor.rng = actor.rng.wrapping_mul(9_377).wrapping_add(9_439);
            if let Some(child) = arena
                .objects
                .model13_spawned_children
                .iter_mut()
                .find(|child| child.active && child.source_entity_index == slot)
            {
                child.life = i16::try_from((actor.rng & 7) + 8)
                    .expect("final encounter effect lifetime fits i16");
            } else {
                return Err(format!(
                    "final encounter 10/14 constructor lost source slot{slot}"
                ));
            }
        }
    }

    Ok(close)
}

/// Exact `sub_4BD00` row defaults. The required feature bit is checked before
/// slot allocation; a rejected mission or full source arena creates no boss.
pub(crate) fn construct_row(
    slot: u16,
    seed: u16,
    position: Position,
    max_life: i32,
    feature_byte: u8,
    source_counter: u8,
    terrain: &SessionTerrain,
    particles: &[ParticleParameter],
) -> Result<Option<EntitySnapshot>, String> {
    if feature_byte & SOURCE_FEATURE_MASK == 0 {
        return Ok(None);
    }
    let animation_limit = particle_animation_limit(particles)?;

    let mut row = crate::world::terrain::cave_features::new_event(slot, seed, position);
    row.class = 5;
    row.model = SOURCE_MODEL;
    row.record[67] = 5;
    row.record[68] = SOURCE_MODEL;
    row.set_source_action(SOURCE_INITIAL_ACTION);
    row.record[60] = 1;
    row.record[61] = 64;
    row.set_phase(source_counter);
    row.record[69] = 3;
    row.set_control_flags(row.control_flags | 0x4880_0001);
    row.set_subspell_index(0);
    row.set_source_dword_10(0);
    row.set_source_byte_46(0);
    row.bind_frame_zero_max_life(max_life);
    row.set_mana(SOURCE_INITIAL_MANA);
    row.set_position(Position {
        z: terrain.ground_height(position),
        ..position
    });
    // sub_4BD00's array yaw and SetEntityShiftRot(1024,1280). The source
    // entity FOV is separate and stays at NewEvent's default.
    put_word(&mut row, 86, 512);
    put_word(&mut row, 88, 1024);
    put_word(&mut row, 90, 1024);
    put_word(&mut row, 92, 1280);
    put_word(&mut row, 94, SOURCE_PARTICLE);
    row.record[97] = animation_limit;
    row.particle_parameter_index = Some(SOURCE_PARTICLE);
    row.parameter_relation = Some(SOURCE_DESCRIPTOR);
    row.record[164..168].copy_from_slice(&(u32::from(SOURCE_DESCRIPTOR) + 1).to_le_bytes());
    Ok(Some(row))
}

/// Final Level25/internal24 authored record379 (`type5/subtype10`) producer.
/// Eruption91 is a different class10/model10 reward jar and does not call here.
pub(crate) fn allocate_authored(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    position: Position,
    max_life: i32,
    feature_byte: u8,
) -> Result<Option<u16>, String> {
    if feature_byte & SOURCE_FEATURE_MASK == 0 {
        return Ok(None);
    }
    let _ = particle_animation_limit(particles)?;
    let mut counter = runtime
        .constructor_counters()
        .ok_or_else(|| "final encounter source constructor counter is absent".to_owned())?[10];
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(None);
    };
    let seed = arena.new_event_rng(slot);
    let Some(row) = construct_row(
        slot,
        seed,
        position,
        max_life,
        feature_byte,
        counter,
        terrain,
        particles,
    )?
    else {
        return Ok(None);
    };
    counter = counter.wrapping_add(1);
    runtime.bytes[crate::native_world::RUNTIME_BYTES + 10] = counter;
    arena.objects.source_rng.insert(slot, seed);
    let live_position = row.position;
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, live_position, true, false)?;
    Ok(Some(slot))
}

pub(crate) fn write(arena: &mut SourceArena, actor: Actor) -> bool {
    let Some(row) = arena
        .entities
        .get_mut(usize::from(actor.slot))
        .filter(|row| row.active && row.class == 5 && row.model == SOURCE_MODEL)
    else {
        return false;
    };
    store(row, actor);
    true
}

/// Source 22270/222B0 runs after the reached sound call. It grounds the
/// current fixed-address occupant before reading the current player pose.
fn finish_source_tail(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    runtime: &mut RuntimeSnapshot,
    parameters: &[[u8; 34]],
    slot: u16,
    frame: Frame,
    apply_world: &mut ApplyEncounterAction<'_>,
) -> Result<(), String> {
    if let Some(kind) = arena.objects.live_arena_kind(slot) {
        if kind == crate::native_world::ArenaObjectKind::AuthoredModel17 {
            let current = arena.objects.authored_model17.iter_mut()
                .find(|row| row.active && row.source_entity_index == slot)
                .ok_or("final encounter tail lost its current model17")?;
            current.position.z = terrain.ground_height(current.position);
            if current.life < 10 { return Ok(()); }
            return Err("final encounter tail current model17 lacks the source facing carrier".to_owned());
        }
        return Err(format!("final encounter tail slot{slot} has unsupported current {kind:?}"));
    }
    let row = arena.entities.get_mut(usize::from(slot))
        .ok_or_else(|| format!("final encounter tail source address {slot} is absent"))?;
    let mut position = row.position;
    position.z = terrain.ground_height(position);
    row.set_position(position);
    if row.life < 10 { return Ok(()); }

    let EncounterResponse::PlayerPose { position: player, yaw: player_yaw } = apply_world(
        arena, terrain, runtime, EncounterAction::ReadPlayer { slot: frame.player_slot },
    )? else {
        return Err("final encounter tail lost its current player pose".to_owned());
    };
    let row = &mut arena.entities[usize::from(slot)];
    let bucket = (((i32::from(row.yaw) - i32::from(player_yaw)) >> 3) & 0xf0) >> 4;
    if bucket <= 2 {
        row.set_yaw(player_yaw.wrapping_add(384) & 0x07ff);
    } else if (13..=15).contains(&bucket) {
        // This is the literal decompiled +6, not an inferred +1536.
        row.set_yaw(player_yaw.wrapping_add(6) & 0x07ff);
    } else {
        let turn = match row.record[72] {
            0 => {
                row.set_source_roll(crate::heading_for_positions(row.position, player) as i16);
                true
            }
            1 => true,
            2 => {
                let side = if frame.source_frame_timing & 1 != 0 { 512_i16 } else { -512_i16 };
                row.set_source_roll(player_yaw.wrapping_add(1024).wrapping_add(side) & 0x07ff);
                row.record[72] = 1;
                true
            }
            3 => { row.set_source_roll(row.yaw); false }
            _ => false,
        };
        if turn {
            let index = row.parameter_relation
                .ok_or("final encounter facing descriptor is absent")?;
            let parameter = parameters.get(usize::from(index))
                .ok_or("final encounter facing descriptor is out of bounds")?;
            let _nominal = u16::from_le_bytes([parameter[4], parameter[5]]);
            // 58350 ignores that nominal word and clamps by unsigned word2C.
            let maximum = i16::try_from(word(row, 48).min(1024)).expect("source angle cap fits i16");
            row.set_yaw(row.yaw.wrapping_add(crate::turn_toward(row.yaw, row.source_roll(), maximum)) & 0x07ff);
        } else {
            row.set_yaw(row.yaw & 0x07ff);
        }
    }
    Ok(())
}

/// Integrator seam for the actual UpdateEntities source row. Typed state is
/// decoded for one callback and committed before returned producers enter the
/// shared same-pass tail.
pub(crate) fn step_row(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    entity_parameters: &[[u8; 34]],
    slot: u16,
    frame: Frame,
    apply_world: &mut ApplyEncounterAction<'_>,
) -> Result<Effects, String> {
    let mut row = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| row.active && row.class == 5 && row.model == SOURCE_MODEL)
        .cloned()
        .ok_or_else(|| format!("final encounter callback lost slot{slot}"))?;
    let mut actor = load(&row).ok_or_else(|| format!("final encounter row{slot} is malformed"))?;
    if actor.flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT != 0 {
        return Ok(Effects::default());
    }
    match actor.action {
        84 => {
            let kill_credit =
                crate::native_world::creatures::raw_lifecycle::prekill(arena, slot, 80)?;
            return Ok(Effects {
                kill_credit,
                ..Effects::default()
            });
        }
        85 => {
            crate::native_world::creatures::creature_24::mc2::kill(
                arena, terrain, particles, slot,
            )?;
            return Ok(Effects {
                hide: true,
                ..Effects::default()
            });
        }
        _ => {}
    }
    let source_callback = actor.action == SOURCE_INITIAL_ACTION;
    let phase_zero = source_callback && actor.phase == 0;
    let death_tail = source_callback && (12..=15).contains(&actor.phase);
    if actor.action == SOURCE_INITIAL_ACTION && actor.phase == 14 {
        // 21030 plays this before the phase-14 decrement and world effects.
        apply_world(arena, terrain, runtime, EncounterAction::Sound {
            site: SoundSite::DeathRumble,
            emitter: SoundEmitter::Slot(slot),
            sample: 10,
        })?;
    }
    let frame = Frame {
        debug_damage_owner: arena.objects.debug_damage_owner,
        #[cfg(test)]
        damage_trace: arena.handle(slot).map(|handle| (handle, arena.objects.events().len())),
        ..frame
    };
    let mut effects = super::step(&mut actor, frame, particles)?;
    if phase_zero {
        if !runtime.set_final_boss_active_counter(1) {
            return Err("final encounter source active-counter word is absent".to_owned());
        }
        runtime.bytes.get_mut(0x87a..0x87c)
            .ok_or("final encounter progress word0x87a is absent")?
            .copy_from_slice(&60_i16.to_le_bytes());
        // Source phase0 publishes its own fields before the burial walk.
        store(&mut row, actor);
        arena.entities[usize::from(slot)] = row.clone();
        apply_world(arena, terrain, runtime, EncounterAction::ClearFootprint {
            position: actor.position, width: 38, height: 38, owner: actor.source_id,
        })?;
    }
    if let Some(pressure) = effects.player_pressure {
        // 21AB0 clears the start bit before the world move; its phase timer
        // is written only after the movement and sound have returned.
        arena.entities[usize::from(slot)].set_subspell_index(actor.subspell_index);
        apply_world(arena, terrain, runtime, EncounterAction::Pressure(pressure))?;
        if pressure.palette_submod.is_some() {
            apply_world(arena, terrain, runtime, EncounterAction::Sound {
                site: SoundSite::Pressure,
                emitter: SoundEmitter::CurrentSourceId(slot),
                sample: 19,
            })?;
        }
    }
    if effects.kill_all_creatures {
        apply_world(
            arena,
            terrain,
            runtime,
            EncounterAction::KillCreatures {
                player: frame.player_slot,
            },
        )?;
    }
    if effects.refresh_creatures {
        apply_world(arena, terrain, runtime, EncounterAction::Refresh)?;
    }
    if effects.request_approach_step {
        effects.request_approach_step = false;
        if approach_step(
            arena,
            runtime,
            terrain,
            &mut actor,
            frame,
            &mut effects,
            apply_world,
        )? {
            actor.phase = 4;
            actor.subspell_index |= 0x80;
        }
    }
    let position = actor.position;
    let rng = actor.rng;
    store(&mut row, actor);
    arena.objects.source_rng.insert(slot, rng);
    arena.entities[usize::from(slot)] = row;
    #[cfg(test)]
    if let Some(receipt) = effects.damage_receipt.take() {
        let current = &arena.entities[usize::from(slot)];
        assert_eq!(arena.handle(slot), Some(receipt.target), "boss damage commits to the same current generation");
        assert_eq!((current.life, current.word_26(), current.source_upkeep_word_62()),
            (receipt.life_after, receipt.mailbox.1, 0),
            "actual sub22190 actor store publishes life/attacker and clears the mailbox owner");
        crate::native_world::area_damage::trace_player_damage_consumption(receipt);
    }
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    materialize_summons(arena, runtime, terrain, particles, slot, frame.player_slot, &mut effects, apply_world)?;
    materialize_source_effects(arena, runtime, terrain, &mut effects, frame.player_slot, apply_world)?;
    if effects.clear_stage_variable_count && !runtime.clear_active_stage_variable_count() {
        return Err("final encounter could not clear the active StageVar count".to_owned());
    }
    if !phase_zero && let Some(counter) = effects.final_boss_active_counter
        && !runtime.set_final_boss_active_counter(counter)
    {
        return Err("final encounter source active-counter word is absent".to_owned());
    }
    // Phase12 can allocate a typed model17 at the executing fixed address;
    // phase15 can allocate raw Volcano9 there. Read the current occupant's
    // byte3E after NewEvent, never the predecessor's captured counter.
    let current_counter = if death_tail {
        match arena.objects.live_arena_kind(slot) {
            Some(crate::native_world::ArenaObjectKind::AuthoredModel17) => Some(
                arena.objects.authored_model17().iter()
                    .find(|row| row.active && row.source_entity_index == slot)
                    .ok_or("final encounter death-tail model17 lost its current carrier")?
                    .phase,
            ),
            None => Some(arena.entities[usize::from(slot)].phase),
            Some(kind) => return Err(format!(
                "final encounter death-tail slot{slot} has no current counter for {kind:?}"
            )),
        }
    } else {
        None
    };
    if current_counter.is_some_and(|counter| counter & 3 == 0) {
        // LABEL48 is after death/reward allocation and its current-address
        // writes, immediately before the source animation tail.
        apply_world(arena, terrain, runtime, EncounterAction::Sound {
            site: SoundSite::DeathPeriodic,
            emitter: SoundEmitter::Slot(slot),
            sample: 63,
        })?;
        effects.sounds.push(63);
    }
    if source_callback {
        finish_source_tail(arena, terrain, runtime, entity_parameters, slot, frame, apply_world)?;
    }
    Ok(effects)
}

/// Source sub_223E0 and sub_21F60 run immediately before action80. The
/// population lists are frozen at pass start; callbacks still use the live
/// numeric arena scan, so a higher newly allocated slot can run this pass.
fn source_player_attack_eligible(player: &EntitySnapshot) -> bool {
    // 21AB0 rejects the source null address and byte1 bit4 (0x400).
    player.index != 0 && player.life >= 0 && !player.drawing_disabled()
}

pub(crate) fn scheduled_step(
    arena: &mut SourceArena,
    runtime: &mut RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    shared_spells: &mut crate::native_world::CampaignSpellState,
    particles: &[ParticleParameter],
    entity_parameters: &[[u8; 34]],
    animations: &crate::source_animation::SourceAnimationResidency,
    animation_action: Option<&mut crate::source_animation::SourceAnimationAction<'_>>,
    slot: u16,
    player_slot: u16,
    families: &[Vec<u16>; 29],
    class9: &[u16],
    setting_30: u8,
    source_frame_timing: u8,
    apply_world: &mut ApplyScheduledEncounterAction<'_>,
) -> Result<Effects, String> {
    let player = arena
        .entities
        .get(usize::from(player_slot))
        .filter(|row| row.active && row.class == 3)
        .ok_or_else(|| format!("final encounter player slot{player_slot} is absent"))?;
    let mut frame = Frame {
        player_slot,
        player_source_id: player.source_id,
        player_position: player.position,
        player_alive: source_player_attack_eligible(player),
        player_class: player.class,
        player_model: player.model,
        source_setting: u16::from(setting_30),
        source_frame_timing,
        pressure_speed: runtime
            .final_boss_pressure_speed()
            .ok_or("final encounter pressure-speed word is absent")?,
        // The source intentionally scans the model0 chain for all three
        // counters; changing these to19/21 would alter summon selection.
        model0_count: families[0].len() as u16,
        model19_count: families[0].len() as u16,
        model21_count: families[0].len() as u16,
        model25_count: families[25]
            .iter()
            .filter(|&&slot| {
                arena
                    .entities
                    .get(usize::from(slot))
                    .is_some_and(|row| row.action != 200)
            })
            .count() as u16,
        ..Frame::default()
    };
    if arena
        .entities
        .get(usize::from(slot))
        .is_some_and(|row| row.action == 80)
    {
        frame.close_creature =
            super::protection::apply(arena, terrain, slot, shared_spells, particles, class9)?;
    }
    // sub_221F0 reads only the animation reached by this actual callback.
    // An unrelated resident entry may have an undefined lookahead and must
    // not make a different phase fail before it could perform the read.
    let timer_particle = arena
        .entities
        .get(usize::from(slot))
        .and_then(load)
        .and_then(|actor| {
            if actor.action != SOURCE_INITIAL_ACTION
                || actor.flags & crate::native_world::ENTITY_DRAW_DISABLED_BIT != 0
            {
                return None;
            }
            match actor.phase {
                6 => Some(343),
                10 => Some(344),
                13 if actor.timer.wrapping_sub(1) <= 0 => Some(345),
                _ => None,
            }
        });
    if let Some(index) = timer_particle {
        let particle = particles
            .get(index)
            .ok_or_else(|| format!("final encounter requires retained particle{index}"))?;
        particle
            .animation_limit()
            .ok_or_else(|| format!("final encounter particle{index} has invalid animation mode"))?;
        if let Some(action) = animation_action {
            action(particle.base_tmap, true)?;
        }
        frame.source_animation_timer = animations.boss_timer_read(particle.base_tmap)?;
    }
    let mut scoped = |arena: &mut SourceArena, terrain: &mut SessionTerrain,
                      runtime: &mut RuntimeSnapshot, action| {
        apply_world(arena, terrain, runtime, shared_spells, action)
    };
    step_row(arena, runtime, terrain, particles, entity_parameters, slot, frame, &mut scoped)
}

#[cfg(test)]
#[path = "mc2_tests.rs"]
mod tests;
