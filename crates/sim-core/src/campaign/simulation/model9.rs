use super::award_source_spell_experience;
#[cfg(test)]
use super::test_trace::{
    MODEL9_CALLBACK_TRACE, MODEL9_CONVERSION_RECEIPTS, Model9CallbackReceipt, Model9CallbackState,
    Model9ConversionOutcome, Model9ConversionReceipt, model9_callback_new_effects,
};
use crate::campaign::source_arena::SourceArena;
#[cfg(test)]
use crate::native_world::area_damage;
use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;
use crate::native_world::{
    Mc2Simulation, RenderableMapSeed, RuntimeRelation,
    campaign_shared_families, creatures, source_target,
};
use crate::{FlightWorld, Position};

impl Mc2Simulation {
    pub(super) fn visit_model9(
        &mut self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        #[cfg(test)]
        {
            let entry = MODEL9_CALLBACK_TRACE.with(|trace| {
                let trace = trace.borrow();
                let (target, receipts) = trace.as_ref()?;
                let arena = &self.session.state.live.arena;
                (receipts.len() < 64 && arena.handle(source_slot) == Some(*target)).then(|| {
                    (
                        *target,
                        Model9CallbackState::capture(&arena.entities[usize::from(source_slot)]),
                        area_damage::effect_damage_trace_len(),
                        (0..arena.entities.len())
                            .map(|slot| {
                                arena.slot_generation(
                                    u16::try_from(slot).expect("source arena slot fits u16"),
                                )
                            })
                            .collect::<Vec<_>>(),
                    )
                })
            });
            let result = self.step_imported_model9(
                source_slot,
                pass_start_class5_model_slots,
                pass_start_class3_slots,
            );
            if let Some((source, entry, entry_damage_trace_cursor, generations_before)) = entry {
                let live = &self.session.state.live;
                let arena = &live.arena;
                let context = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                let receipt = Model9CallbackReceipt {
                    source,
                    entry,
                    exit: Model9CallbackState::capture(&arena.entities[usize::from(source_slot)]),
                    exit_handle: arena.handle(source_slot),
                    entry_damage_trace_cursor,
                    exit_damage_trace_cursor: area_damage::effect_damage_trace_len(),
                    new_effects: model9_callback_new_effects(arena, context, &generations_before),
                };
                MODEL9_CALLBACK_TRACE.with(|trace| {
                    if let Some((_, receipts)) = trace.borrow_mut().as_mut() {
                        receipts.push(receipt);
                    }
                });
            }
            result?;
        }
        #[cfg(not(test))]
        self.step_imported_model9(
            source_slot,
            pass_start_class5_model_slots,
            pass_start_class3_slots,
        )?;
        Ok(())
    }

    pub(super) fn step_imported_model9(
        &mut self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let action = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.index == source_slot
                    && source.class == 5
                    && source.model == 9
            })
            .map(|source| source.action)
            .ok_or_else(|| format!("model-9 callback lost source slot {source_slot}"))?;
        if matches!(action, 74 | 75)
            || action == 79
                && !matches!(
                    self.session.state.live.arena.entities[usize::from(source_slot)].record[77],
                    1 | 3..=5
                )
        {
            let live = &mut self.session.state.live;
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                collision_shapes: self.session.definition.collision_shapes(),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let outcome = if action == 75 {
                creatures::skeleton::step_linked_source_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    &self.session.definition.presentation.entity_parameters,
                    source_slot,
                    &pass_start_class5_model_slots[9],
                    context,
                )
            } else if action == 79
                && live.arena.entities[usize::from(source_slot)].record[77] != 14
            {
                creatures::skeleton::step_other_stage_source_slot(
                    &mut live.arena,
                    &live.core.runtime,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    &self.session.definition.presentation.entity_parameters,
                    source_slot,
                    &pass_start_class5_model_slots[9],
                    pass_start_class3_slots,
                    context,
                )
            } else {
                creatures::skeleton::step_alliance_source_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    &self.session.definition.presentation.particles,
                    &self.session.definition.presentation.entity_parameters,
                    source_slot,
                    &pass_start_class5_model_slots[9],
                    context,
                )
            }?;
            for (owner, family) in outcome.feedback {
                award_source_spell_experience(live, owner, family, 1);
            }
            if let Some(target) = outcome.target_feedback
                && target == live.core.state.entity_index
                && live
                    .arena
                    .entities
                    .get(usize::from(target))
                    .is_some_and(|row| (row.class, row.model) == (3, 0))
            {
                live.core.state.music_countdown = 100;
            }
            return Ok(());
        }
        match action {
            73 => {
                return self.step_imported_model9_action73(
                    source_slot,
                    pass_start_class5_model_slots,
                    pass_start_class3_slots,
                );
            }
            79 => {
                if matches!(
                    self.session.state.live.arena.entities[usize::from(source_slot)].record[77],
                    3..=5
                ) {
                    let live = &mut self.session.state.live;
                    let context = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((
                            live.core.state.entity_index,
                            live.core.state.position,
                            live.player_life,
                        )),
                        player_orientation: Some((
                            live.core.state.yaw,
                            live.core.state.roll_accumulator,
                        )),
                        collision_shapes: self.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    return creatures::skeleton::step_actor_stage_in_arena(
                        &mut live.arena,
                        &live.core.runtime,
                        &mut live.terrain,
                        &self.session.definition.presentation.particles,
                        &self.session.definition.presentation.entity_parameters,
                        source_slot,
                        pass_start_class5_model_slots,
                        context,
                    );
                }
                return self
                    .step_imported_model9_action79(source_slot, &pass_start_class5_model_slots[9]);
            }
            76 => return self.step_imported_model9_pre_kill(source_slot),
            77 => return self.step_imported_model9_kill(source_slot),
            72 => {}
            _ => {
                return Err(format!(
                    "model-9 handler rejects action {action} at source slot {source_slot}"
                ));
            }
        }

        let pose = self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.movement_particle))?;
        let _source = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.index == source_slot
                    && source.class == 5
                    && source.model == 9
                    && source.action == 72
            })
            .ok_or_else(|| format!("model-9 callback lost source slot {source_slot}"))?;
        let source = &mut self.session.state.live.arena.entities[usize::from(source_slot)];
        let outcome = campaign_shared_families::step_model9_action72(source, pose)
            .map_err(|error| error.to_string())?;
        let Some(stage_relation) = outcome.stage_relation_to_advance else {
            return Ok(());
        };

        let stage_index = u8::try_from(stage_relation).map_err(|_| {
            format!("model-9 StageVar relation {stage_relation} exceeds source byte width")
        })?;
        let live = &mut self.session.state.live;
        creatures::stage_route::bind_source(
            &mut live.arena,
            &mut live.core.runtime,
            source_slot,
            stage_index,
        )?;
        Ok(())
    }

    pub(super) fn model9_particle_pose(
        &self,
        particle_index: usize,
    ) -> std::result::Result<campaign_shared_families::ParticlePose, String> {
        let particle = self
            .session
            .definition
            .presentation
            .particles
            .get(particle_index)
            .copied()
            .ok_or_else(|| {
                format!("model-9 transition needs presentation particle {particle_index}")
            })?;
        let animation_limit = campaign_shared_families::particle_animation_limit(
            particle.render_mode,
        )
        .ok_or_else(|| {
            format!(
                "model-9 particle {particle_index} render mode {} has no remc2 animation limit",
                particle.render_mode,
            )
        })?;
        Ok(campaign_shared_families::ParticlePose {
            animation_limit,
            array_yaw: i16::try_from(particle.rotation_speed / 2)
                .map_err(|_| format!("model-9 particle {particle_index} yaw exceeds i16"))?,
            array_pitch: i16::try_from(particle.speed / 2)
                .map_err(|_| format!("model-9 particle {particle_index} pitch exceeds i16"))?,
            array_roll: i16::try_from(particle.speed / 2)
                .map_err(|_| format!("model-9 particle {particle_index} roll exceeds i16"))?,
            array_fov: i16::try_from(particle.rotation_speed / 2)
                .map_err(|_| format!("model-9 particle {particle_index} fov exceeds i16"))?,
        })
    }

    pub(super) fn model9_current_damage_target(
        arena: &crate::campaign::source_arena::SourceArena,
        context: source_target::Context<'_>,
        slot: u16,
    ) -> std::result::Result<Option<campaign_shared_families::Model9DamageTarget>, String> {
        if slot == 0 {
            return Ok(arena.entities.first().map(|row| {
                campaign_shared_families::Model9DamageTarget {
                    source_slot: 0,
                    source_id: row.source_id,
                    class: row.class,
                    model: row.model,
                }
            }));
        }
        source_target::read(arena, context, slot).map(|target| {
            target.map(|target| campaign_shared_families::Model9DamageTarget {
                source_slot: slot,
                source_id: target.source_id,
                class: target.class,
                model: target.model,
            })
        })
    }

    pub(super) fn step_imported_model9_action79(
        &mut self,
        source_slot: u16,
        frozen_model9_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let reaction_pose =
            self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.reaction_particle))?;
        let (stage_index, mut source) = {
            let live = &self.session.state.live;
            let source = &live.arena.entities[usize::from(source_slot)];
            (usize::from(source.record_bytes()[76]), source.clone())
        };
        let descriptor_flags = source
            .parameter_relation
            .and_then(|index| {
                self.session
                    .definition
                    .presentation
                    .entity_parameters
                    .get(usize::from(index))
            })
            .map(|descriptor| descriptor[32]);
        let outcome = {
            let live = &self.session.state.live;
            let arena = &live.arena;
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                map_type: Some(live.terrain.map_type()),
                player: Some((
                    live.core.state.entity_index,
                    live.core.state.position,
                    live.player_life,
                )),
                player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
                collision_shapes: self.session.definition.collision_shapes(),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            campaign_shared_families::step_model9_action79(
                &mut source,
                &live.terrain,
                || match live
                    .core
                    .runtime
                    .stage_variables
                    .get(stage_index)
                    .map(|stage| stage.relation)
                {
                    Some(RuntimeRelation::AxisScalar(packed)) => Ok(Position {
                        x: packed as u16,
                        y: (packed >> 16) as u16,
                        z: 0,
                    }),
                    relation => Err(format!(
                        "StageVar1 {stage_index} needs a packed axis target, found {relation:?}"
                    )),
                },
                &arena.entities,
                frozen_model9_slots,
                |slot| {
                    source_target::read(arena, context, slot).map(|peer| {
                        peer.map(|peer| campaign_shared_families::Model9Peer {
                            source_slot: slot,
                            source_id: peer.source_id,
                            position: peer.position,
                        })
                    })
                },
                |slot| Self::model9_current_damage_target(arena, context, slot),
                descriptor_flags,
                reaction_pose,
            )
        };
        let position = source.position;
        let completed = match &outcome {
            Ok(completed)
            | Err(campaign_shared_families::Model9Action79Error::StageAxisRead {
                completed, ..
            })
            | Err(campaign_shared_families::Model9Action79Error::PeerRead { completed, .. }) => {
                Some(*completed)
            }
            Err(_) => None,
        };
        // Publish movement and population writes even when a reached read fails.
        self.session.state.live.arena.entities[usize::from(source_slot)] = source;
        if let Some(completed) = completed {
            if completed.population_decrement {
                self.session
                    .state
                    .live
                    .arena
                    .decrement_source_creature_population();
            }
            self.session
                .state
                .live
                .arena
                .objects
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .map_err(|error| {
                    let map_error =
                        format!("model-9 source slot {source_slot} map sync failed: {error}");
                    match &outcome {
                        Err(primary) => format!("{primary}; {map_error}"),
                        Ok(_) => map_error,
                    }
                })?;
        }
        outcome.map(|_| ()).map_err(|error| error.to_string())
    }

    pub(super) fn step_imported_model9_action73(
        &mut self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
    ) -> std::result::Result<(), String> {
        let movement_pose =
            self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.movement_particle))?;
        let reaction_pose =
            self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.reaction_particle))?;
        let parameter = &self.session.definition.presentation.entity_parameters
            [usize::from(MC2_SKELETON_ASSETS.descriptor)];
        let scan_period = u16::from_le_bytes([parameter[26], parameter[27]]);
        if scan_period == 0 {
            return Err("Skeleton descriptor scan period is zero".into());
        }
        let awareness_radius = i32::from(i16::from_le_bytes([parameter[28], parameter[29]]));
        let sight_angle = u16::from_le_bytes([parameter[30], parameter[31]]);
        let live = &self.session.state.live;
        let mut targets = Vec::new();
        for (model, slots) in pass_start_class5_model_slots.iter().enumerate() {
            if !matches!(model, 4 | 12 | 13) {
                continue;
            }
            for &slot in slots {
                let Some(position) = live.arena.class5_position(slot) else {
                    continue;
                };
                let raw = &live.arena.entities[usize::from(slot)];
                let (source_id, half_width, control_flags) = if let Some(row) = live
                    .arena
                    .objects
                    .authored_class5
                    .iter()
                    .find(|row| row.source_entity_index == slot)
                {
                    (slot, row.shift_rot_x, 8)
                } else if let Some(row) = live
                    .arena
                    .objects
                    .bee_creatures
                    .iter()
                    .find(|row| row.source_entity_index == slot)
                {
                    (
                        row.entity_id,
                        row.shift_rot_x as i16,
                        row.control_flags,
                    )
                } else if let Some(row) = live
                    .arena
                    .house_residents()
                    .iter()
                    .find(|row| row.active && row.source_entity_index == slot)
                {
                    (row.source_id, row.collision_half_width, row.control_flags)
                } else if raw.active && raw.class == 5 {
                    (raw.source_id, raw.array_pitch(), raw.control_flags)
                } else {
                    return Err(format!(
                        "Skeleton acquisition has no authoritative target geometry for slot {slot}"
                    ));
                };
                targets.push(campaign_shared_families::Model9ScanTarget {
                    identity: campaign_shared_families::Model9DamageTarget {
                        source_slot: slot,
                        source_id,
                        class: 5,
                        model: model as u8,
                    },
                    position,
                    half_width,
                    control_flags,
                });
            }
        }
        // dword_38519 is the frozen class-3 player list, not the class-5
        // creature list. In particular its model 2 is a player selector.
        for &slot in pass_start_class3_slots {
            let raw = &live.arena.entities[usize::from(slot)];
            targets.push(campaign_shared_families::Model9ScanTarget {
                identity: campaign_shared_families::Model9DamageTarget {
                    source_slot: slot,
                    source_id: raw.source_id,
                    class: 3,
                    model: raw.model,
                },
                position: raw.position,
                half_width: raw.array_pitch(),
                control_flags: raw.control_flags,
            });
        }
        targets.sort_by_key(|target| target.identity.source_slot);
        let mut source = live.arena.entities[usize::from(source_slot)].clone();
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            map_type: Some(live.terrain.map_type()),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let outcome = campaign_shared_families::step_model9_action73(
            &mut source,
            &live.terrain,
            &live.arena.entities,
            |slot| Self::model9_current_damage_target(&live.arena, context, slot),
            movement_pose,
            reaction_pose,
            scan_period,
            awareness_radius,
            sight_angle,
            &targets,
        );
        let position = source.position;
        let live = &mut self.session.state.live;
        live.arena.entities[usize::from(source_slot)] = source;
        let outcome = outcome.map_err(|error| error.to_string())?;
        if outcome.population_decrement {
            live.arena.decrement_source_creature_population();
        }
        live.arena
            .objects
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .map_err(|error| format!("Skeleton movement map sync failed: {error}"))?;
        if let Some(prey_slot) = outcome.prey_to_consume {
            // Unlike action 74, action 73 inherits identity only for a
            // player-owned producer (`sub_203D0`, LABEL_79).
            let id = live.arena.entities[usize::from(source_slot)].source_id;
            let inherit = outcome.inherit_identity
                || live
                    .arena
                    .entities
                    .get(usize::from(id))
                    .is_some_and(|row| row.class == 3);
            self.convert_model9_prey(source_slot, prey_slot, scan_period, inherit)?;
        }
        Ok(())
    }

    pub(super) fn convert_model9_prey(
        &mut self,
        producer_slot: u16,
        prey_slot: u16,
        scan_period: u16,
        inherit_identity: bool,
    ) -> std::result::Result<(), String> {
        let pose = self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.initial_particle))?;
        let parameter = &self.session.definition.presentation.entity_parameters
            [usize::from(MC2_SKELETON_ASSETS.descriptor)];
        let material_mask =
            u32::from_le_bytes(parameter[20..24].try_into().expect("descriptor dword"));
        let ground_clearance = i16::from_le_bytes([parameter[12], parameter[13]]);
        let live = &mut self.session.state.live;
        let mut position = live
            .arena
            .class5_position(prey_slot)
            .ok_or_else(|| format!("Skeleton conversion lost prey {prey_slot}"))?;
        let producer_id = live.arena.entities[usize::from(producer_slot)].source_id;
        #[cfg(test)]
        let record_conversion = {
            // Capture both identities before hide or NewEvent can retire or
            // replace their fixed source addresses.
            let producer = live
                .arena
                .handle(producer_slot)
                .expect("live conversion producer");
            let prey = live
                .arena
                .handle(prey_slot)
                .expect("live conversion prey");
            move |outcome| {
                MODEL9_CONVERSION_RECEIPTS.with(|receipts| {
                    receipts.borrow_mut().push(Model9ConversionReceipt {
                        producer,
                        prey,
                        outcome,
                    });
                })
            }
        };
        // DisableEntityDrawing04 precedes NewEvent even when allocation fails.
        if let Some(prey) = live
            .arena
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == prey_slot)
        {
            prey.drawing_enabled = false;
        } else if let Some(prey) = live
            .arena
            .objects
            .house_residents
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == prey_slot)
        {
            prey.drawing_enabled = false;
            prey.control_flags |= crate::campaign::source_record::SOURCE_DISABLED_FLAG;
        } else if let Some(prey) = live
            .arena
            .objects
            .castle_defenders
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == prey_slot)
        {
            prey.hide();
        } else {
            live.ordinary.disable_villager_source(prey_slot);
        }
        live.arena.entities[usize::from(prey_slot)].disable_drawing();
        let Some(slot) = live.arena.objects.allocate_slot() else {
            #[cfg(test)]
            record_conversion(Model9ConversionOutcome::AllocationFailed);
            return Ok(());
        };
        let rng = live.arena.objects.new_event_rng(slot);
        let phase = live.arena.objects.class5_model9_constructor_phase;
        live.arena.objects.class5_model9_constructor_phase = phase.wrapping_add(1);
        position.z = live.terrain.ground_height(position);
        let mut child = campaign_shared_families::construct_skeleton_source(
            slot,
            rng,
            position,
            phase,
            scan_period,
            pose,
        );
        if let Err(error) = live
            .arena
            .objects
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: position.x,
                y: position.y,
            })
        {
            live.arena
                .objects
                .release_slot(slot, Some(child.entity_rng));
            #[cfg(test)]
            record_conversion(Model9ConversionOutcome::MapInsertionFailed);
            return Err(format!("Skeleton conversion map insertion failed: {error}"));
        }
        let old_head = live.arena.objects.map_chains.old_map_entity(slot);
        child.record[26..28].copy_from_slice(&old_head.to_le_bytes());
        child.record[28..30].copy_from_slice(
            &live
                .arena
                .objects
                .map_chains
                .next_entity(slot)
                .to_le_bytes(),
        );
        if campaign_shared_families::skeleton_placement_blocked(
            &live.terrain,
            position,
            material_mask,
            ground_clearance,
        ) {
            live.arena
                .objects
                .release_slot(slot, Some(child.entity_rng));
            #[cfg(test)]
            record_conversion(Model9ConversionOutcome::PlacementBlocked);
            return Ok(());
        }
        if old_head != 0
            && !live
                .arena
                .objects
                .live_arena_slots()
                .iter()
                .any(|(slot, _)| *slot == old_head)
            && let Some(head) = live
                .arena
                .entities
                .get_mut(usize::from(old_head))
                .filter(|row| row.active)
        {
            head.record[28..30].copy_from_slice(&slot.to_le_bytes());
        }
        if inherit_identity {
            child.source_id = producer_id;
            child.record[30..32].copy_from_slice(&producer_id.to_le_bytes());
        }
        live.arena
            .objects
            .source_rng
            .insert(slot, child.entity_rng);
        live.arena
            .objects
            .converted_skeleton_origins
            .insert(slot, producer_slot);
        live.arena.entities[usize::from(slot)] = child;
        #[cfg(test)]
        record_conversion(Model9ConversionOutcome::Published {
            child: live
                .arena
                .handle(slot)
                .expect("published conversion child"),
        });
        Ok(())
    }

    pub(super) fn step_imported_model9_pre_kill(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let live = &mut self.session.state.live;
        imported_model9_pre_kill(&mut live.arena, source_slot)
    }

    pub(super) fn step_imported_model9_kill(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let source = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.index == source_slot
                    && source.class == 5
                    && source.model == 9
                    && source.action == 77
            })
            .cloned()
            .ok_or_else(|| format!("model-9 kill callback lost source slot {source_slot}"))?;
        if source.phase & 7 != 0 {
            return Ok(());
        }

        let source_rng = if source.mana > 0 {
            campaign_shared_families::next_source_rng16(source.entity_rng)
        } else {
            source.entity_rng
        };
        self.session.state.live.arena.entities[usize::from(source_slot)]
            .set_entity_rng(source_rng);
        if source.mana > 0 {
            let live = &mut self.session.state.live;
            live.arena.source_rng.insert(source_slot, source_rng);
            crate::world::effects::spawn_death_mana_sphere(
                &mut live.arena,
                &mut live.terrain,
                source_slot,
                source.position,
                source.yaw,
                source.mana,
                source.source_player_entity_index(),
            )?;
            if !crate::world::effects::clear_replacement_mana_owner(&mut live.arena, source_slot)?
            {
                live.arena.entities[usize::from(source_slot)].set_source_player_entity_index(0);
            }
            live.arena.source_owner.insert(source_slot, 0);
        }
        let newborn = self.spawn_source_death_burst(source_slot)?;
        if !crate::world::effects::hide_birth_replacement(
            &mut self.session.state.live.arena,
            source_slot,
            newborn,
        )? {
            self.session.state.live.arena.entities[usize::from(source_slot)].disable_drawing();
        }
        Ok(())
    }
}

fn imported_model9_pre_kill(
    arena: &mut SourceArena,
    source_slot: u16,
) -> std::result::Result<(), String> {
    let mut child_slot = arena.entities[usize::from(source_slot)].word_34();
    let mut visited = 0_usize;
    while child_slot != 0 {
        let child = arena
            .entities
            .get_mut(usize::from(child_slot))
            .filter(|child| child.active && child.index == child_slot)
            .ok_or_else(|| {
                format!("model-9 source slot {source_slot} has invalid pre-kill child {child_slot}")
            })?;
        child.set_source_action(77);
        child_slot = child.word_34();
        visited += 1;
        if visited >= arena.entities.len() {
            return Err(format!(
                "model-9 source slot {source_slot} has a cyclic pre-kill child chain"
            ));
        }
    }
    arena.entities[usize::from(source_slot)].set_source_action(77);
    Ok(())
}
