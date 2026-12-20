//! Campaign bindings for skeleton.
use super::*;

#[derive(Default)]
pub(crate) struct SkeletonStep {
    pub(crate) feedback: Vec<(u16, u8)>,
    pub(crate) target_feedback: Option<u16>,
}

pub(super) fn put(row: &mut EntitySnapshot, offset: usize, value: u16) {
    row.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(super) struct SkeletonArrowLaunch {
    pub(super) parent: crate::campaign::source_arena::SourceEntityHandle,
    pub(super) child: crate::campaign::source_arena::SourceEntityHandle,
    pub(super) source_class: u8,
    pub(super) model: u8,
    pub(super) particle: u16,
    pub(super) payload: u16,
    pub(super) attacker: u16,
    pub(super) target: u16,
}

#[cfg(test)]
std::thread_local! {
    static SKELETON_ARROW_LAUNCHES: std::cell::RefCell<Vec<SkeletonArrowLaunch>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub(super) fn take_skeleton_arrow_launches() -> Vec<SkeletonArrowLaunch> {
    SKELETON_ARROW_LAUNCHES.with(|receipts| std::mem::take(&mut *receipts.borrow_mut()))
}

fn blink(
    arena: &mut SourceArena,
    row: &mut EntitySnapshot,
    clear: bool,
    context: source_target::Context<'_>,
) -> Result<(), String> {
    let bits = crate::native_world::creatures::firefly::alliance_blink_bits(
        word(row, 50),
        word(row, 52),
        row.phase,
        clear,
    );
    row.set_control_flags((row.control_flags & !0x0600_0000) | bits);
    crate::native_world::creatures::firefly::alliance_blink_chain(
        arena,
        row.word_34(),
        bits,
        context,
    )
}

/// Shared source damage prelude, before either movement or Alliance filtering.
fn consume(
    arena: &SourceArena,
    row: &mut EntitySnapshot,
    context: source_target::Context<'_>,
) -> Result<u8, String> {
    consume_skeleton_damage(row, arena.entities.len(), |child| {
        Ok(source_target::read(arena, context, child)?.map(|current| SkeletonDamageLink {
            life: current.life,
            attacker: current.relations.attacker.unwrap_or(0),
            next: current.relations.next.unwrap_or(0),
        }))
    })
}

fn movement(
    arena: &mut SourceArena,
    row: &mut EntitySnapshot,
    terrain: &SessionTerrain,
) -> Result<(), String> {
    let (_, _, decrement) = campaign_shared_families::step_model9_source_movement(row, terrain)
        .map_err(|error| error.to_string())?;
    if decrement {
        arena.objects.decrement_source_creature_population();
    }
    Ok(())
}

fn bind_particle(
    row: &mut EntitySnapshot,
    particle: u16,
    particles: &[ParticleParameter],
) -> Result<(), String> {
    let descriptor = *particles
        .get(usize::from(particle))
        .ok_or_else(|| format!("Skeleton requires retained particle{particle}"))?;
    crate::world::terrain::cave_features::bind_particle(row, particle, descriptor)
}

/// Source sub_20EC0, including its same-owner refusal.
fn attack_visual(
    arena: &SourceArena,
    row: &mut EntitySnapshot,
    particles: &[ParticleParameter],
    context: source_target::Context<'_>,
) -> Result<(), String> {
    let target_slot = row.source_word_96();
    let target = if target_slot == 0 {
        arena
            .entities
            .first()
            .map(|target| (target.source_id, target.class, target.model))
    } else {
        source_target::read(arena, context, target_slot)?
            .map(|target| (target.source_id, target.class, target.model))
    }
    .ok_or_else(|| format!("Skeleton target address {target_slot} is invalid"))?;
    if row.source_id == target.0 {
        row.set_source_action(73);
    } else {
        row.set_actual_speed(0);
        bind_particle(row, campaign_shared_families::MC2_SKELETON_ASSETS.reaction_particle, particles)?;
        row.record[69] = target.1;
        row.record[70] = target.2;
    }
    Ok(())
}

/// sub_1CDA0 uses the ordinary source9/13 arrow carrier and its existing
/// collision/damage/reclaim consumer. Its tail differs from Archer's tail.
fn shoot(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    row: &EntitySnapshot,
    target: source_target::View,
    particles: &[ParticleParameter],
) -> Result<(bool, Option<u16>), String> {
    use crate::native_world::creatures::archer::ArcherChildRequest;
    #[cfg(test)]
    let producer_handle = arena.handle(row.index);
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok((false, None));
    };
    let replaced_root = slot == row.index;
    let base = if replaced_root {
        crate::Position::default()
    } else {
        row.position
    };
    let request = ArcherChildRequest {
        parent_entity_index: row.index,
        parent_entity_id: if replaced_root { slot } else { row.source_id },
        parent_word_0x96: if replaced_root {
            0
        } else {
            row.source_word_96()
        },
        parent_roll: row.source_roll(),
        parent_position: base,
        parent_fov: 0,
        target_entity_index: target.slot,
        target_class: if slot == target.slot { 9 } else { target.class },
        target_model: if slot == target.slot {
            13
        } else {
            target.model
        },
        target_position: if slot == target.slot {
            base
        } else {
            target.position
        },
    };
    arena
        .objects
        .initialize_class9_model13_child(slot, request, false)
        .ok_or_else(|| format!("Skeleton arrow allocation lost source slot {slot}"))?;
    let particle = particles
        .get(usize::from(campaign_shared_families::MC2_SKELETON_ASSETS.arrow_particle))
        .ok_or("Skeleton arrow needs particle203")?;
    let position = crate::Position {
        z: base.z.wrapping_add(if replaced_root {
            // The source parent is already the newly bound particle195 row
            // when sub_1CDA0 reads its current array.roll for this lift.
            let particle = particles
                .get(195)
                .ok_or("Skeleton arrow needs particle195")?;
            (particle.speed / 2).wrapping_mul(2) as i16
        } else {
            row.array_roll()
        }),
        ..base
    };
    let child = arena
        .objects
        .authored_class5_archer_children
        .iter_mut()
        .find(|child| child.source_entity_index == slot)
        .ok_or("Skeleton arrow lost its owned carrier")?;
    child.position = position;
    child.particle_index = campaign_shared_families::MC2_SKELETON_ASSETS.arrow_particle;
    child.subspell_index = if !replaced_root && row.source_player_entity_index() != 0 {
        crate::level_definition::SKELETON_CLASS_PROPERTIES.owned_arrow_damage
    } else {
        crate::level_definition::SKELETON_CLASS_PROPERTIES.arrow_damage
    };
    // Particle array.fov is a collision axis, not the entity's angular fov.
    child.fov = 0;
    child.shift_rot_x = (particle.speed / 2).wrapping_mul(2) as i16;
    child.shift_rot_y = (particle.rotation_speed / 2).wrapping_mul(2) as i16;
    child.collision_half_width = (particle.speed / 2).wrapping_mul(2) as i16;
    child.collision_vertical_offset = (particle.rotation_speed / 2) as i16;
    child.collision_half_height = (particle.rotation_speed / 2).wrapping_mul(2) as i16;
    #[cfg(test)]
    let birth = (
        child.source_class, child.model, child.particle_index, child.subspell_index,
        child.entity_id, child.word_0x96,
    );
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    #[cfg(test)]
    if let (Some(producer), Some(child)) = (producer_handle, arena.handle(slot)) {
        SKELETON_ARROW_LAUNCHES.with(|receipts| {
            receipts.borrow_mut().push(SkeletonArrowLaunch {
                parent: producer, child, source_class: birth.0, model: birth.1,
                particle: birth.2, payload: birth.3, attacker: birth.4, target: birth.5,
            });
        });
    }
    let player_feedback =
        crate::native_world::WorldObjectState::apply_creature_fireball_target_feedback(
            &mut arena.entities,
            target.slot,
        );
    if replaced_root {
        // sub_20C50 rereads this address after sub_1CDA0. The replacement
        // is no longer action74, so sub_20F20 applies to the current arrow.
        let particle = particles
            .get(usize::from(campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle))
            .ok_or("Skeleton exit needs particle201")?;
        let child = arena
            .objects
            .authored_class5_archer_children
            .iter_mut()
            .find(|child| child.source_entity_index == slot)
            .ok_or("replacement arrow lost its carrier")?;
        child.actual_speed = child.minimum_speed;
        child.particle_index = campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle;
        child.xtype = 3;
        child.xsubtype = u8::MAX;
        child.dword_0x10 = 50;
        child.collision_half_width = (particle.speed / 2) as i16;
        child.collision_vertical_offset = (particle.rotation_speed / 2) as i16;
        child.collision_half_height = (particle.rotation_speed / 2) as i16;
        child.fov = 0;
        child.shift_rot_x = child.collision_half_width;
        child.shift_rot_y = child.collision_half_height;
    }
    Ok((replaced_root, player_feedback.then_some(target.slot)))
}

fn publish_stage_row(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    row: &mut EntitySnapshot,
) -> Result<(), String> {
    let slot = row.index;
    row.set_map_links(
        arena.objects.map_chains.old_map_entity(slot),
        arena.objects.map_chains.next_entity(slot),
    );
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row.clone();
    crate::world::effects::sync_position(arena, terrain, slot, row.position, true, false)
}

fn settle_stage_row(row: &mut EntitySnapshot, terrain: &SessionTerrain, descriptor: &[u8; 34]) {
    let ground = terrain.ground_height(row.position);
    let clearance = i16::from_le_bytes([descriptor[12], descriptor[13]]);
    let descent = i16::from_le_bytes([descriptor[14], descriptor[15]]);
    if row.position.z > ground {
        row.position.z = row.position.z.wrapping_add(descent);
    }
    if i32::from(row.position.z as i16) <= i32::from(ground) + i32::from(clearance) {
        row.position.z = ground.wrapping_add(clearance);
    }
    row.set_position(row.position);
}

/// Remaining source `sub_1D5D0(72)` branches. Existing point, actor-follow,
/// and Alliance routes remain in their established family owners.
pub(crate) fn step_other_stage_source_slot(
    arena: &mut SourceArena,
    runtime: &crate::native_world::RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    parameters: &[[u8; 34]],
    slot: u16,
    frozen_model9: &[u16],
    frozen_class3: &[u16],
    context: source_target::Context<'_>,
) -> Result<SkeletonStep, String> {
    let mut row = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| row.active && (row.class, row.model, row.action) == (5, 9, 79))
        .cloned()
        .ok_or_else(|| format!("Skeleton stage callback lost source slot {slot}"))?;
    let mode = row.record[77];
    if !matches!(mode, 2 | 6..=10 | 12 | 13 | 16 | 17) {
        // sub_1D5D0's default is a literal return; the outer dispatcher owns
        // the still-applicable source phase and callback epilogues.
        return Ok(SkeletonStep::default());
    }
    let descriptor = parameters
        .get(usize::from(row.parameter_relation.unwrap_or(
            campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
        )))
        .ok_or("Skeleton stage descriptor is absent")?;
    let mut outcome = SkeletonStep::default();
    match mode {
        2 | 6..=9 => {
            let point = if mode == 2 {
                let relation = runtime
                    .stage_variables
                    .get(usize::from(row.record[76]))
                    .ok_or("Skeleton guard stage is absent")?
                    .relation;
                let crate::native_world::RuntimeRelation::AxisScalar(packed) = relation else {
                    return Err("Skeleton guard stage is not a point".into());
                };
                Some(crate::Position {
                    x: packed as u16,
                    y: (packed >> 16) as u16,
                    z: 0,
                })
            } else {
                None
            };
            let far = point.is_some_and(|point| {
                (i32::from(row.position.x as i16) - i32::from(point.x as i16)).abs() > 3072
                    || (i32::from(row.position.y as i16) - i32::from(point.y as i16)).abs() > 3072
            });
            let hit = consume(arena, &mut row, context)?;
            arena.entities[usize::from(slot)] = row.clone();
            match hit {
                2 => row.set_source_action(76),
                1 => {
                    let attacker = row.word_26();
                    let same = if attacker == 0 {
                        let sentinel = &arena.entities[0];
                        (sentinel.class, sentinel.model) == (5, 9)
                    } else {
                        source_target::read(arena, context, attacker)?
                            .is_some_and(|target| (target.class, target.model) == (5, 9))
                    };
                    if !same {
                        row.set_source_word_96(attacker);
                        row.record[77] = 10;
                        row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 });
                    }
                    settle_stage_row(&mut row, terrain, descriptor);
                }
                _ if far || descriptor[32] & 2 == 0 => {
                    movement(arena, &mut row, terrain)?;
                    publish_stage_row(arena, terrain, &mut row)?;
                    if far && row.phase & 7 == 0 {
                        if row.control_flags & 0x40000 == 0 {
                            row.set_source_roll(crate::heading_for_positions(
                                row.position,
                                point.unwrap(),
                            ) as i16);
                            if row.phase & 63 == 0 {
                                let first =
                                    campaign_shared_families::next_source_rng16(row.entity_rng);
                                let second = campaign_shared_families::next_source_rng16(first);
                                row.set_entity_rng(second);
                                let sign = 2 * (i32::from(first % 157) / 79) - 1;
                                row.set_source_roll(
                                    ((i32::from(row.source_roll())
                                        + sign * (i32::from(second & 255) + 85))
                                        & 2047) as i16,
                                );
                            }
                        }
                        for &peer in frozen_model9 {
                            let Some(peer) = source_target::read(arena, context, peer)? else {
                                continue;
                            };
                            if peer.source_id != row.source_id
                                && (i32::from(row.position.x as i16)
                                    - i32::from(peer.position.x as i16))
                                .abs()
                                    < i32::from(row.array_pitch())
                                && (i32::from(row.position.y as i16)
                                    - i32::from(peer.position.y as i16))
                                .abs()
                                    < i32::from(row.array_pitch())
                            {
                                row.set_source_roll(crate::heading_for_positions(
                                    peer.position,
                                    row.position,
                                ) as i16);
                                break;
                            }
                        }
                    } else if !far && row.phase & 15 == 0 && row.control_flags & 0x40000 == 0 {
                        let rng = campaign_shared_families::next_source_rng16(row.entity_rng);
                        row.set_entity_rng(rng);
                        row.set_source_roll(
                            row.source_roll().wrapping_add((rng % 113 + 142) as i16) & 2047,
                        );
                    }
                }
                _ => {}
            }
            if mode == 2 && row.action == 79 && row.record[77] == 2 && row.record[61] != 0 {
                let period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
                if period == 0 {
                    return Err("Skeleton guard scan period is zero".into());
                }
                if u16::from(row.phase) % period == 0 {
                    let range = i32::from(i16::from_le_bytes([descriptor[28], descriptor[29]]));
                    let half_angle = u16::from_le_bytes([descriptor[30], descriptor[31]]);
                    let mut nearest = u32::MAX;
                    let mut selected = None;
                    for &candidate in frozen_class3 {
                        let Some(target) = source_target::read(arena, context, candidate)? else {
                            continue;
                        };
                        if target.control_flags & 0x20 != 0 {
                            continue;
                        }
                        let dx = i32::from(target.position.x) - i32::from(row.position.x);
                        let dy = i32::from(target.position.y.wrapping_sub(row.position.y) as i16);
                        let distance = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)) as u32;
                        let heading = crate::heading_for_positions(row.position, target.position);
                        if distance <= range.wrapping_mul(range) as u32
                            && distance < nearest
                            && (crate::angle_distance(i32::from(row.yaw), i32::from(heading))
                                as u16)
                                < half_angle
                        {
                            nearest = distance;
                            selected = Some(candidate);
                        }
                    }
                    if let Some(target) = selected {
                        row.set_source_word_96(target);
                        row.record[77] = 10;
                        row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 });
                    }
                }
            }
        }
        10 => row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 }),
        12 => {
            let parent = source_target::read(arena, context, word(&row, 44))?;
            if parent.is_none_or(|parent| parent.life < 0) {
                row.disable_drawing();
                arena.entities[usize::from(slot)] = row.clone();
            }
            // Even the missing parent is source address zero: 1E4D0 hides
            // first, then still copies that sentinel's current pose.
            let sentinel = &arena.entities[0];
            let (mut position, yaw, roll) = if let Some(parent) = parent {
                (
                    parent.position,
                    parent
                        .yaw
                        .ok_or("Skeleton Morph parent has no current yaw")?,
                    parent
                        .roll
                        .ok_or("Skeleton Morph parent has no current roll")?,
                )
            } else {
                (sentinel.position, sentinel.yaw, sentinel.source_roll())
            };
            position.z = position.z.max(0);
            row.set_position(position);
            row.set_yaw(yaw);
            row.set_source_roll(roll);
        }
        13 | 16 => {
            let parent_slot = word(&row, 44);
            let parent = source_target::read(arena, context, parent_slot)?
                .filter(|parent| parent.life >= 0 && !parent.drawing_disabled());
            if parent.is_none() {
                put(&mut row, 50, 0);
            } else if mode == 13 {
                let remaining = word(&row, 50).wrapping_sub(1);
                put(&mut row, 50, remaining);
            }
            if (word(&row, 50) as i16) <= 0 {
                publish_stage_row(arena, terrain, &mut row)?;
                crate::native_world::creatures::creature_24::mc2::expire(
                    arena,
                    terrain,
                    particles,
                    slot,
                    mode == 13,
                )?;
                return Ok(outcome);
            }
            let parent = parent.expect("source parent checked before summoned stage");
            let mut target = source_target::read(arena, context, row.source_word_96())?
                .filter(|target| target.life > 0 && !target.drawing_disabled());
            if target.is_none() {
                row.set_source_word_96(0);
                if row.phase & 7 == 0 {
                    let mut nearest = u32::MAX;
                    for &candidate in frozen_class3 {
                        let Some(current) = source_target::read(arena, context, candidate)? else {
                            continue;
                        };
                        if current.source_id == parent.source_id || !matches!(current.model, 0 | 1)
                        {
                            continue;
                        }
                        let dx =
                            i32::from(current.position.x.wrapping_sub(parent.position.x) as i16);
                        let dy =
                            i32::from(current.position.y.wrapping_sub(parent.position.y) as i16);
                        let distance = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)) as u32;
                        if distance < nearest {
                            nearest = distance;
                            target = Some(current);
                        }
                    }
                    row.set_source_word_96(target.map_or(0, |target| target.slot));
                }
            }
            if target.is_none() {
                row.set_source_word_96(parent_slot);
            }
            let hit = consume(arena, &mut row, context)?;
            arena.entities[usize::from(slot)] = row.clone();
            if hit == 2 {
                put(&mut row, 50, 1);
            } else {
                movement(arena, &mut row, terrain)?;
                publish_stage_row(arena, terrain, &mut row)?;
                if hit == 1 {
                    let attacker = row.word_26();
                    let same = if attacker == 0 {
                        let sentinel = &arena.entities[0];
                        (sentinel.class, sentinel.model) == (5, 9)
                    } else {
                        source_target::read(arena, context, attacker)?
                            .is_some_and(|attacker| (attacker.class, attacker.model) == (5, 9))
                    };
                    if attacker != parent_slot && !same {
                        row.set_source_word_96(attacker);
                        row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 });
                        outcome.feedback.push((parent_slot, 19));
                    }
                } else if row.phase & 7 == 0 {
                    if let Some(leader) = source_target::read(arena, context, row.source_word_96())?
                    {
                        if row.control_flags & 0x40000 == 0 {
                            row.set_source_roll(crate::heading_for_positions(
                                row.position,
                                leader.position,
                            ) as i16);
                            if row.phase & 63 == 0 {
                                let first =
                                    campaign_shared_families::next_source_rng16(row.entity_rng);
                                let second = campaign_shared_families::next_source_rng16(first);
                                row.set_entity_rng(second);
                                let sign = 2 * (i32::from(first % 157) / 79) - 1;
                                row.set_source_roll(
                                    ((i32::from(row.source_roll())
                                        + sign * (i32::from(second & 255) + 85))
                                        & 2047) as i16,
                                );
                            }
                        }
                        for &peer in frozen_model9 {
                            let Some(peer) = source_target::read(arena, context, peer)? else {
                                continue;
                            };
                            if peer.source_id != row.source_id
                                && (i32::from(row.position.x) - i32::from(peer.position.x)).abs()
                                    < i32::from(row.array_pitch())
                                && (i32::from(row.position.y) - i32::from(peer.position.y)).abs()
                                    < i32::from(row.array_pitch())
                            {
                                row.set_source_roll(crate::heading_for_positions(
                                    peer.position,
                                    row.position,
                                ) as i16);
                                break;
                            }
                        }
                    }
                }
            }
            if let Some(target) = target {
                let target_position = if target.slot == slot {
                    row.position
                } else {
                    source_target::read(arena, context, target.slot)?
                        .map_or(target.position, |current| current.position)
                };
                if row.phase & 7 == 0
                    && crate::distance_3d_wrapped(row.position, target_position)
                        < u32::from(u16::from_le_bytes([descriptor[28], descriptor[29]]))
                {
                    row.set_source_action(74);
                }
            } else {
                row.set_source_word_96(0);
                let remaining = word(&row, 50).wrapping_sub(4);
                put(&mut row, 50, remaining);
            }
        }
        17 => {
            movement(arena, &mut row, terrain)?;
            publish_stage_row(arena, terrain, &mut row)?;
            if row.life < 0 {
                row.disable_drawing();
            } else if let Some(target) = source_target::read(arena, context, row.source_word_96())?
                .filter(|target| target.life >= 0 && !target.drawing_disabled())
            {
                row.set_source_roll(
                    crate::heading_for_positions(row.position, target.position) as i16
                );
                row.set_actual_speed(row.actual_speed.wrapping_sub(8));
                if row.actual_speed <= 16 {
                    row.record[77] = 16;
                }
            } else {
                row.record[77] = 16;
            }
        }
        _ => unreachable!(),
    }
    if row.action == 74 {
        arena.entities[usize::from(slot)] = row.clone();
        attack_visual(arena, &mut row, particles, context)?;
    }
    publish_stage_row(arena, terrain, &mut row)?;
    Ok(outcome)
}

/// Source action75 (`sub_20E50`/`sub_1C560`), including the same-pass
/// action74 presentation tail. The linked address is resolved as it exists
/// during this callback; the frozen model list is membership, not a snapshot.
pub(crate) fn step_linked_source_slot(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    parameters: &[[u8; 34]],
    slot: u16,
    frozen_model9: &[u16],
    context: source_target::Context<'_>,
) -> Result<SkeletonStep, String> {
    let mut row = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| row.active && (row.class, row.model, row.action) == (5, 9, 75))
        .cloned()
        .ok_or_else(|| format!("Skeleton linked callback lost source slot {slot}"))?;
    let link = row.word_32();
    if link == 0 {
        // This return precedes the mailbox, child chain, movement and pose.
        row.set_source_action(73);
        arena.entities[usize::from(slot)] = row;
        return Ok(SkeletonStep::default());
    }

    let parent = source_target::read(arena, context, link)?;
    let parent_valid = parent.is_some_and(|parent| {
        parent.life >= 0 && !parent.drawing_disabled() && (parent.class, parent.model) == (5, 9)
    });
    let hit = consume(arena, &mut row, context)?;
    arena.entities[usize::from(slot)] = row.clone();
    if hit == 0 {
        movement(arena, &mut row, terrain)?;
        // sub_1B8C0 has already published its movement/population side
        // effects before the subsequent parent and frozen-list reads.
        let position = row.position;
        row.set_map_links(
            arena.objects.map_chains.old_map_entity(slot),
            arena.objects.map_chains.next_entity(slot),
        );
        arena.entities[usize::from(slot)] = row.clone();
        crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
        if !parent_valid {
            put(&mut row, 54, 0);
            row.set_source_action(73);
        } else {
            let descriptor = parameters
                .get(usize::from(row.parameter_relation.unwrap_or(
                    campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
                )))
                .ok_or("Skeleton linked descriptor is absent")?;
            let period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
            if period == 0 {
                return Err("Skeleton linked scan period is zero".into());
            }
            if u16::from(row.phase) % period == 0 {
                let parent_row = if link == slot {
                    row.clone()
                } else {
                    arena
                        .entities
                        .get(usize::from(link))
                        .cloned()
                        .ok_or_else(|| format!("Skeleton linked address {link} is invalid"))?
                };
                match parent_row.action {
                    72 | 73 | 75 => {
                        if parent_row.action == 75 {
                            put(&mut row, 54, parent_row.word_32());
                        }
                        arena.entities[usize::from(slot)] = row.clone();
                        let target_slot = row.word_32();
                        let target_position = if target_slot == 0 {
                            arena.entities[0].position
                        } else if target_slot == slot {
                            row.position
                        } else {
                            source_target::read(arena, context, target_slot)?
                                .ok_or_else(|| {
                                    format!("Skeleton linked target {target_slot} is invalid")
                                })?
                                .position
                        };
                        row.set_source_roll(crate::heading_for_positions(
                            row.position,
                            target_position,
                        ) as i16);
                        arena.entities[usize::from(slot)] = row.clone();
                        for &peer_slot in frozen_model9 {
                            let Some(peer) = source_target::read(arena, context, peer_slot)? else {
                                continue;
                            };
                            if peer.source_id != row.source_id
                                && (i32::from(row.position.x as i16)
                                    - i32::from(peer.position.x as i16))
                                .abs()
                                    < 256
                                && (i32::from(row.position.y as i16)
                                    - i32::from(peer.position.y as i16))
                                .abs()
                                    < 256
                            {
                                row.set_source_roll(crate::heading_for_positions(
                                    peer.position,
                                    row.position,
                                ) as i16);
                                break;
                            }
                        }
                        let max_speed =
                            i16::from_le_bytes([parent_row.record[138], parent_row.record[139]]);
                        row.set_actual_speed(max_speed.wrapping_add(parent_row.actual_speed));
                    }
                    74 | 78 => {
                        row.set_source_word_96(parent_row.source_word_96());
                        put(&mut row, 54, 0);
                        row.set_source_action(parent_row.action);
                    }
                    _ => {
                        put(&mut row, 54, 0);
                        row.set_source_action(73);
                    }
                }
            }
        }
    } else {
        let attacker = row.word_26();
        if parent_valid {
            let parent_row = if link == slot {
                &mut row
            } else {
                arena
                    .entities
                    .get_mut(usize::from(link))
                    .ok_or_else(|| format!("Skeleton linked address {link} is invalid"))?
            };
            let descriptor = parameters
                .get(usize::from(parent_row.parameter_relation.unwrap_or(
                    campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
                )))
                .ok_or("Skeleton linked parent descriptor is absent")?;
            parent_row.set_source_word_96(attacker);
            put(parent_row, 54, 0);
            parent_row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 });
        }
        put(&mut row, 54, 0);
        if hit == 2 {
            row.set_source_action(76);
        } else {
            let descriptor = parameters
                .get(usize::from(row.parameter_relation.unwrap_or(
                    campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
                )))
                .ok_or("Skeleton linked descriptor is absent")?;
            row.set_source_word_96(attacker);
            row.set_source_action(if descriptor[32] & 8 != 0 { 78 } else { 74 });
            let ground = terrain.ground_height(row.position);
            let clearance = i16::from_le_bytes([descriptor[12], descriptor[13]]);
            let descent = i16::from_le_bytes([descriptor[14], descriptor[15]]);
            if row.position.z > ground {
                row.position.z = row.position.z.wrapping_add(descent);
            }
            if i32::from(row.position.z as i16) <= i32::from(ground) + i32::from(clearance) {
                row.position.z = ground.wrapping_add(clearance);
            }
            row.set_position(row.position);
        }
    }
    if row.action == 74 {
        arena.entities[usize::from(slot)] = row.clone();
        attack_visual(arena, &mut row, particles, context)?;
    }
    let position = row.position;
    row.set_map_links(
        arena.objects.map_chains.old_map_entity(slot),
        arena.objects.map_chains.next_entity(slot),
    );
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    Ok(SkeletonStep::default())
}

/// The source action79 Alliance branch and actual action74 attack. Normal
/// action73's mimic scan remains in its existing owner; action74 is sub_20C50.
pub(crate) fn step_alliance_source_slot(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    parameters: &[[u8; 34]],
    slot: u16,
    frozen_model9: &[u16],
    context: source_target::Context<'_>,
) -> Result<SkeletonStep, String> {
    let mut row = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| {
            row.active && row.class == 5 && row.model == 9 && matches!(row.action, 74 | 79)
        })
        .cloned()
        .ok_or_else(|| format!("Skeleton callback lost source slot {slot}"))?;
    let descriptor = parameters
        .get(usize::from(row.parameter_relation.unwrap_or(campaign_shared_families::MC2_SKELETON_ASSETS.descriptor)))
        .ok_or("Skeleton descriptor is absent")?;
    let scan_period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
    let range = u16::from_le_bytes([descriptor[28], descriptor[29]]);
    let mut outcome = SkeletonStep::default();
    if row.action == 79 {
        if row.record[77] != 14 {
            return Err("Skeleton Alliance stage requires mode14".into());
        }
        let remaining = (word(&row, 50) as i16).wrapping_sub(1);
        put(&mut row, 50, remaining as u16);
        if remaining > 0 {
            blink(arena, &mut row, false, context)?;
        }
        let parent_slot = word(&row, 44);
        let parent = if remaining > 0 {
            source_target::read(arena, context, parent_slot)?.filter(|parent| parent.life > 0)
        } else {
            None
        };
        if let Some(parent) = parent {
            let saved_target = row.source_word_96();
            row.set_source_word_96(parent_slot);
            let hit = consume(arena, &mut row, context)?;
            if hit == 2 {
                put(&mut row, 50, 1);
            } else {
                movement(arena, &mut row, terrain)?;
                if hit == 1 {
                    let attacker = row.word_26();
                    let same_model = source_target::read(arena, context, attacker)?
                        .is_some_and(|actor| actor.class == 5 && actor.model == 9);
                    if attacker != parent_slot && !same_model {
                        row.set_source_word_96(attacker);
                        row.set_source_action(74);
                        outcome.feedback.push((parent_slot, 19));
                    }
                } else if row.phase & 7 == 0 {
                    if row.control_flags & 0x40000 == 0 {
                        row.set_source_roll(crate::heading_for_positions(
                            row.position,
                            parent.position,
                        ) as i16);
                        if row.phase & 63 == 0 {
                            let first = row.entity_rng.wrapping_mul(9377).wrapping_add(9439);
                            let second = first.wrapping_mul(9377).wrapping_add(9439);
                            row.set_entity_rng(second);
                            let sign = 2 * (i32::from(first % 157) / 79) - 1;
                            row.set_source_roll(
                                ((i32::from(row.source_roll())
                                    + sign * (i32::from(second & 255) + 85))
                                    & 2047) as i16,
                            );
                        }
                    }
                    for &peer in frozen_model9 {
                        let Some(peer) = source_target::read(arena, context, peer)? else {
                            continue;
                        };
                        if peer.source_id != row.source_id
                            && (i32::from(row.position.x) - i32::from(peer.position.x)).abs()
                                < i32::from(row.array_pitch())
                            && (i32::from(row.position.y) - i32::from(peer.position.y)).abs()
                                < i32::from(row.array_pitch())
                        {
                            row.set_source_roll(crate::heading_for_positions(
                                peer.position,
                                row.position,
                            ) as i16);
                            break;
                        }
                    }
                }
            }
            let selected = parent
                .relations
                .target
                .filter(|target| *target != 0)
                .or(parent.relations.attacker.filter(|target| *target != 0))
                .unwrap_or(saved_target);
            row.set_source_word_96(selected);
            if let Some(target) = source_target::read(arena, context, selected)? {
                if (target.relations.parent == Some(parent_slot)
                    && target.relations.stage_mode == Some(14))
                    || target.life <= 0
                    || target.control_flags & 0x400 != 0
                {
                    row.set_source_word_96(0);
                } else if crate::distance_3d_wrapped(row.position, target.position)
                    < u32::from(range)
                {
                    row.set_source_action(74);
                    outcome.feedback.push((parent_slot, 24));
                }
            }
        } else {
            row.record[77] = 10;
            row.record[76] = word(&row, 78) as u8;
            put(&mut row, 44, 0);
            row.set_source_word_96(0);
            blink(arena, &mut row, true, context)?;
        }
        if row.action == 74 {
            attack_visual(arena, &mut row, particles, context)?;
        }
    } else {
        let hit = consume(arena, &mut row, context)?;
        if hit == 2 {
            row.set_source_action(76);
        } else if hit == 1 {
            row.set_source_word_96(row.word_26());
        } else {
            movement(arena, &mut row, terrain)?;
            let mut allowed = true;
            if row.record[77] == 14 {
                blink(arena, &mut row, false, context)?;
                let remaining = (word(&row, 50) as i16).wrapping_sub(1);
                put(&mut row, 50, remaining as u16);
                allowed = remaining > 0;
                if allowed
                    && let Some(parent) = source_target::read(arena, context, word(&row, 44))?
                {
                    let selected = parent
                        .relations
                        .target
                        .filter(|target| *target != 0)
                        .or(parent.relations.attacker.filter(|target| *target != 0))
                        .unwrap_or(0);
                    allowed = row.source_word_96() != parent.slot
                        && (selected == 0 || selected == row.source_word_96());
                }
            }
            let target = if allowed {
                source_target::read(arena, context, row.source_word_96())?
            } else {
                None
            };
            let candidate = target.map(|target| SkeletonAttackTarget {
                class: target.class, model: target.model, life: target.life,
                control_flags: target.control_flags, position: target.position,
                half_width: target.collision.map_or(0, |shape| shape.half_width),
            });
            if skeleton_attack_gate(&mut row, candidate, scan_period, range)? {
                // Publish movement before the source allocator can replace
                // the address this callback is using.
                let target = target.expect("a firing gate has a live target");
                arena.entities[usize::from(slot)] = row.clone();
                crate::world::effects::sync_position(
                    arena, terrain, slot, row.position, true, false,
                )?;
                let (replaced, feedback) = shoot(arena, terrain, &row, target, particles)?;
                outcome.target_feedback = feedback;
                if replaced { return Ok(outcome); }
            }
        }
        if row.action != 74 {
            row.set_actual_speed(row.minimum_speed());
            bind_particle(&mut row, campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle, particles)?;
            finish_skeleton_attack_exit(&mut row);
        }
    }
    let position = row.position;
    row.set_map_links(
        arena.objects.map_chains.old_map_entity(slot),
        arena.objects.map_chains.next_entity(slot),
    );
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    Ok(outcome)
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(super) struct ActorStageSelection {
    pub(super) position: crate::Position,
    pub(super) stage_index: u8,
    pub(super) peers: Vec<(u16, Option<u8>, Option<u16>)>,
    pub(super) candidates: Vec<(u16, crate::Position)>,
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(super) struct ActorStageVisit {
    pub(super) source: crate::campaign::source_arena::SourceEntityHandle,
    pub(super) before: EntitySnapshot,
    pub(super) after: EntitySnapshot,
    pub(super) target: Option<(
        crate::campaign::source_arena::SourceEntityHandle,
        source_target::View,
    )>,
    pub(super) follow_heading: Option<i16>,
    pub(super) selection: Option<ActorStageSelection>,
}

#[cfg(test)]
std::thread_local! {
    pub(super) static ACTOR_STAGE_VISITS: std::cell::RefCell<Vec<ActorStageVisit>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// sub_20FC0 -> sub_1D7C0/1D700/1D8C0: follow a current actor,
/// optionally attacking it (mode3) or its target (mode4). The shared route
/// prepass owns cache retirement and continuation; this callback never treats
/// a model selector in the StageVar union as a point coordinate.
pub(crate) fn step_actor_stage_in_arena(
    arena: &mut SourceArena,
    runtime: &crate::native_world::RuntimeSnapshot,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    parameters: &[[u8; 34]],
    slot: u16,
    frozen_models: &[Vec<u16>; 29],
    context: source_target::Context<'_>,
) -> Result<(), String> {
    let mut row = arena
        .entities
        .get(usize::from(slot))
        .filter(|row| {
            row.active
                && (row.class, row.model, row.action) == (5, 9, 79)
                && matches!(row.record[77], 3..=5)
        })
        .cloned()
        .ok_or_else(|| format!("Skeleton {slot} lost its actor stage"))?;
    let mode = row.record[77];
    let stage_index = row.record[76];
    let stage = runtime
        .stage_variables
        .get(usize::from(stage_index))
        .filter(|_| stage_index != 0)
        .ok_or_else(|| format!("Skeleton {slot} lost actor StageVar {stage_index}"))?;
    let descriptor = parameters
        .get(usize::from(row.parameter_relation.unwrap_or(
            campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
        )))
        .ok_or_else(|| format!("Skeleton {slot} lacks its actor descriptor"))?;
    if descriptor[32] & 8 != 0 {
        return Err(format!(
            "Skeleton {slot} actor descriptor selects unsupported flee action78"
        ));
    }
    #[cfg(test)]
    let before = row.clone();
    #[cfg(test)]
    let mut observed_target = None;
    #[cfg(test)]
    let mut follow_heading = None;
    #[cfg(test)]
    let mut observed_selection = None;

    let hit = consume(arena, &mut row, context)?;
    match hit {
        0 => {
            movement(arena, &mut row, terrain)?;
            if row.phase & 7 == 0 {
                let target_slot = if stage.flags as u8 & 2 != 0 {
                    if word(&row, 78) == 0 {
                        #[cfg(test)]
                        let mut selection = ActorStageSelection {
                            position: row.position,
                            stage_index,
                            peers: Vec::new(),
                            candidates: Vec::new(),
                        };
                        let mut selected = 0;
                        if stage.flags as u8 & 1 != 0 {
                            for &peer in &frozen_models[9] {
                                let Some(peer) = source_target::read(arena, context, peer)? else {
                                    continue;
                                };
                                #[cfg(test)]
                                selection.peers.push((peer.slot, peer.relations.stage_index, peer.relations.stage_relation));
                                if peer.relations.stage_index == Some(stage_index)
                                    && let Some(cached) =
                                        peer.relations.stage_relation.filter(|slot| *slot != 0)
                                {
                                    selected = cached;
                                    break;
                                }
                            }
                        }
                        if selected == 0 {
                            let model = match stage.relation {
                                crate::native_world::RuntimeRelation::AxisScalar(model)
                                | crate::native_world::RuntimeRelation::Scalar(model) => model,
                                other => {
                                    return Err(format!(
                                        "Skeleton {slot} actor selector is {other:?}"
                                    ));
                                }
                            };
                            let mut nearest_distance = u32::MAX;
                            for &candidate in
                                frozen_models.get(model as usize).into_iter().flatten()
                            {
                                let Some(target) = source_target::read(arena, context, candidate)?
                                else {
                                    continue;
                                };
                                #[cfg(test)]
                                selection.candidates.push((candidate, target.position));
                                let dx = i32::from(
                                    target.position.x.wrapping_sub(row.position.x) as i16
                                );
                                let dy = i32::from(
                                    target.position.y.wrapping_sub(row.position.y) as i16
                                );
                                let distance =
                                    dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy)) as u32;
                                if distance < nearest_distance {
                                    nearest_distance = distance;
                                    selected = candidate;
                                }
                            }
                        }
                        #[cfg(test)]
                        { observed_selection = Some(selection); }
                        put(&mut row, 78, selected);
                    }
                    word(&row, 78)
                } else {
                    match stage.relation {
                        crate::native_world::RuntimeRelation::LiveEntity(slot)
                        | crate::native_world::RuntimeRelation::LiveEntityIndex(slot) => slot,
                        crate::native_world::RuntimeRelation::Null => 0,
                        other => return Err(format!("Skeleton {slot} actor pointer is {other:?}")),
                    }
                };
                if let Some(target) = source_target::read(arena, context, target_slot)? {
                    #[cfg(test)]
                    {
                        observed_target = arena.handle(target_slot).map(|handle| (handle, target));
                    }
                    if row.control_flags & 0x0004_0000 == 0 {
                        row.set_source_roll(crate::heading_for_positions(
                            row.position,
                            target.position,
                        ) as i16);
                        #[cfg(test)]
                        {
                            follow_heading = Some(row.source_roll());
                        }
                        if row.phase & 63 == 0 {
                            let first = campaign_shared_families::next_source_rng16(row.entity_rng);
                            let second = campaign_shared_families::next_source_rng16(first);
                            row.set_entity_rng(second);
                            let sign = 2 * (i32::from(first % 157) / 79) - 1;
                            row.set_source_roll(
                                ((i32::from(row.source_roll())
                                    + sign * (i32::from(second & 255) + 85))
                                    & 2047) as i16,
                            );
                        }
                    }
                    let width = i32::from(row.array_pitch());
                    for &peer in &frozen_models[9] {
                        let Some(peer) = source_target::read(arena, context, peer)? else {
                            continue;
                        };
                        if peer.source_id != row.source_id
                            && (i32::from(row.position.x) - i32::from(peer.position.x)).abs()
                                < width
                            && (i32::from(row.position.y) - i32::from(peer.position.y)).abs()
                                < width
                        {
                            row.set_source_roll(crate::heading_for_positions(
                                peer.position,
                                row.position,
                            ) as i16);
                            break;
                        }
                    }
                    let overlap_width = width
                        + target
                            .collision
                            .map_or(0, |shape| i32::from(shape.half_width));
                    if (i32::from(row.position.x) - i32::from(target.position.x)).abs()
                        < overlap_width
                        && (i32::from(row.position.y) - i32::from(target.position.y)).abs()
                            < overlap_width
                    {
                        row.set_source_roll(crate::heading_for_positions(
                            target.position,
                            row.position,
                        ) as i16);
                    }
                } else if row.phase & 15 == 0 && row.control_flags & 0x0004_0000 == 0 {
                    let rng = campaign_shared_families::next_source_rng16(row.entity_rng);
                    row.set_entity_rng(rng);
                    row.set_source_roll(
                        row.source_roll().wrapping_add((rng % 113 + 142) as i16) & 2047,
                    );
                }
            }
        }
        1 => {
            let attacker_slot = row.word_26();
            let attacker_kind = if attacker_slot == 0 {
                arena
                    .entities
                    .first()
                    .map(|sentinel| (sentinel.class, sentinel.model))
            } else {
                source_target::read(arena, context, attacker_slot)?
                    .map(|attacker| (attacker.class, attacker.model))
            }
            .ok_or_else(|| format!("Skeleton {slot} lost damage attacker {attacker_slot}"))?;
            if attacker_kind != (row.class, row.model) {
                row.set_source_word_96(attacker_slot);
                row.record[77] = 10;
                row.set_source_action(74);
            }
            let ground = terrain.ground_height(row.position);
            let clearance = i16::from_le_bytes([descriptor[12], descriptor[13]]);
            let descent = i16::from_le_bytes([descriptor[14], descriptor[15]]);
            if row.position.z > ground {
                row.position.z = row.position.z.wrapping_add(descent);
            }
            if i32::from(row.position.z as i16) <= i32::from(ground) + i32::from(clearance) {
                row.position.z = ground.wrapping_add(clearance);
            }
            row.set_position(row.position);
        }
        _ => row.set_source_action(76),
    }
    // The mode3/4 wrapper still runs this tail after damage or pre-kill.
    // It rereads the existing cache; it does not perform another acquisition.
    if matches!(mode, 3 | 4) && row.phase & 7 == 0 {
        let actor_slot = if stage.flags as u8 & 2 != 0 {
            word(&row, 78)
        } else {
            match stage.relation {
                crate::native_world::RuntimeRelation::LiveEntity(slot)
                | crate::native_world::RuntimeRelation::LiveEntityIndex(slot) => slot,
                _ => 0,
            }
        };
        if let Some(actor) = source_target::read(arena, context, actor_slot)? {
            let target = if mode == 3 {
                Some(actor)
            } else {
                match actor.relations.target.filter(|slot| *slot != 0) {
                    Some(target) => source_target::read(arena, context, target)?,
                    None => None,
                }
            };
            if let Some(target) = target
                && crate::distance_3d_wrapped(row.position, target.position)
                    <= u32::from(u16::from_le_bytes([descriptor[28], descriptor[29]]))
            {
                row.set_source_word_96(target.slot);
                row.record[77] = 10;
                row.set_source_action(74);
            }
        }
    }
    if row.action == 74 {
        attack_visual(arena, &mut row, particles, context)?;
    }
    #[cfg(test)]
    ACTOR_STAGE_VISITS.with(|visits| {
        let mut visits = visits.borrow_mut();
        if visits.len() < 128 {
            visits.push(ActorStageVisit {
                source: arena.handle(slot).unwrap(),
                before,
                after: row.clone(),
                target: observed_target,
                follow_heading,
                selection: observed_selection,
            });
        }
    });
    let position = row.position;
    row.set_map_links(
        arena.objects.map_chains.old_map_entity(slot),
        arena.objects.map_chains.next_entity(slot),
    );
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)
}

/// Read word94 through the current occupant of a frozen model9-list address.
/// Membership is historical; ownership is read anew, including after reuse.
pub(crate) fn current_source_player_entity_index(
    arena: &SourceArena,
    slot: u16,
) -> Result<Option<u16>, String> {
    use crate::native_world::ArenaObjectKind as Kind;

    if slot == 0 {
        return Ok(None);
    }
    let Some(raw) = arena.entities.get(usize::from(slot)) else {
        return Ok(None);
    };
    let kind = arena
        .objects
        .live_arena_cursor_row(slot)
        .map(|cursor| cursor.kind)
        .or_else(|| {
            (!arena.objects.free_source_slots().contains(&slot))
                .then(|| arena.objects.retained_projectile_kind(slot))
                .flatten()
        });
    let Some(kind) = kind else {
        return Ok(Some(raw.source_player_entity_index()));
    };
    let owner = match kind {
        Kind::ManaSphere => arena
            .objects
            .spheres()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
            .map(|row| row.player_entity_index)
            .ok_or_else(|| format!("Skeleton count lost current sphere at {slot}"))?,
        Kind::CastleRoot => arena
            .objects
            .castle_at(slot)
            .map(|row| row.player_entity_index)
            .ok_or_else(|| format!("Skeleton count lost current Castle at {slot}"))?,
        // Typed creature/common-upkeep ownership is held by the economy's
        // word94 carrier. NewEvent clears that carrier before every reuse;
        // an absent entry is the new occupant's zero, never an old raw row.
        _ => arena.objects.source_owner(slot),
    };
    Ok(Some(owner))
}

/// Source sub_357C0 calls the ordinary sub_4BBB0 constructor, then writes
/// ownership, mana and pose. Rejected placement still consumes phase and RNG.
pub(crate) fn allocate_from_controller(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    particles: &[ParticleParameter],
    descriptor: &[u8; 34],
    birth: Birth,
) -> Result<bool, String> {
    let controller = arena
        .handle(birth.controller_slot)
        .ok_or("Skeleton birth lost its field controller")?;
    let particle = particles
        .get(usize::from(campaign_shared_families::MC2_SKELETON_ASSETS.initial_particle))
        .ok_or("Skeleton constructor needs particle220")?;
    let animation_limit = campaign_shared_families::particle_animation_limit(particle.render_mode)
        .ok_or("Skeleton particle220 has no source animation limit")?;
    let pose = campaign_shared_families::ParticlePose {
        animation_limit,
        array_yaw: (particle.rotation_speed / 2) as i16,
        array_pitch: (particle.speed / 2) as i16,
        array_roll: (particle.speed / 2) as i16,
        array_fov: (particle.rotation_speed / 2) as i16,
    };
    let scan_period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
    if scan_period == 0 {
        return Err("Skeleton descriptor80 has a zero scan period".into());
    }
    let material_mask = u32::from_le_bytes(descriptor[20..24].try_into().unwrap());
    let ground_clearance = i16::from_le_bytes([descriptor[12], descriptor[13]]);
    let Some(slot) = arena.allocate_source_slot_with_terrain(terrain) else {
        return Ok(false);
    };
    let phase = arena.objects.class5_model9_constructor_phase;
    arena.objects.class5_model9_constructor_phase = phase.wrapping_add(1);
    let mut position = birth.position;
    position.z = terrain.ground_height(position);
    let row = campaign_shared_families::construct_skeleton_source(
        slot,
        arena.objects.new_event_rng(slot),
        position,
        phase,
        scan_period,
        pose,
    );
    arena.objects.source_rng.insert(slot, row.entity_rng);
    arena.entities[usize::from(slot)] = row;
    crate::world::effects::sync_position(arena, terrain, slot, position, true, false)?;
    if campaign_shared_families::skeleton_placement_blocked(
        terrain,
        position,
        material_mask,
        ground_clearance,
    ) {
        let rng = arena.entities[usize::from(slot)].entity_rng;
        crate::world::effects::sync_position(arena, terrain, slot, position, false, false)?;
        arena.entities[usize::from(slot)].reclaim_source_row();
        arena.objects.release_slot(slot, Some(rng));
        return Ok(false);
    }
    // NewEvent can reoccupy the controller's fixed address. Source reads its
    // id only after construction; the historical generation stays provenance.
    let owner = arena.entities[usize::from(birth.controller_slot)].source_id;
    let row = &mut arena.entities[usize::from(slot)];
    row.source_id = owner;
    row.record[30..32].copy_from_slice(&owner.to_le_bytes());
    row.set_source_player_entity_index(owner);
    row.set_mana(i32::from(birth.mana));
    row.set_yaw(birth.yaw);
    row.set_source_roll(birth.yaw);
    let child = arena
        .handle(slot)
        .ok_or("Skeleton birth lost its allocated address")?;
    if !arena.bind_raw_creature_origin(
        child,
        CreatureKind::Skeleton,
        CreatureRootOrigin::FieldSummon { controller },
    ) {
        return Err("Skeleton birth lost its generation-bound field origin".into());
    }
    Ok(true)
}
