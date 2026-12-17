//! Fireball construction, guidance, contact and following-boundary reclaim.

use super::projectile_targets::FireballGuidanceTarget;
use crate::native_world::*;
use crate::spells::fireball as rules;

pub(super) const FIREFLY_FIREBALL_PITCH_TURN_LIMIT: i16 = 22;

/// Source fields copied by `sub_693F0` after `sub_6DCA0` returns the ordinary
/// class-9/model-0 Fireball row.  The producer computes the hand/auxiliary
/// transform; the economy owns only the arena product and its callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FireballProjectileLaunchPayload {
    pub origin: FireballProjectileOrigin,
    pub position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub axis_position: Position,
    pub source_id_entity_index: u16,
    pub holder_entity_index: u16,
    pub source_subspell_index: u16,
    pub source_mana: i32,
    pub source_dword_0x10: i32,
    pub target_source_entity_index: u16,
    pub target_class: u8,
    pub target_model: u8,
}

pub(super) fn fireball_target_selector_matches(
    projectile: &FireballProjectileRow,
    class: u8,
    model: u8,
) -> bool {
    !matches!(
        projectile.origin,
        FireballProjectileOrigin::Wyvern
            | FireballProjectileOrigin::Creature18
            | FireballProjectileOrigin::Creature21
            | FireballProjectileOrigin::Cymmerian
            | FireballProjectileOrigin::FinalBoss
            | FireballProjectileOrigin::Creature27
    ) || projectile.target_class == u8::MAX
        || (projectile.target_class == class
            && (projectile.target_model == u8::MAX || projectile.target_model == model))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireballStep {
    pub live: bool,
    pub accuracy: Option<(u16, bool)>,
    pub captured_holder: Option<u16>,
    pub impact_slot: Option<u16>,
    pub reflection: Option<crate::native_world::support_spells::ReboundReflection>,
    pub pending_birth: Option<FireballBirth>,
    pub direct_hit_owner: Option<u16>,
    pub direct_hit_family: Option<u8>,
    pub collision_target: Option<u16>,
    pub incoming_velocity: Option<crate::voxel_world::Point>,
    pub voxel_contact: Option<crate::native_world::VoxelBuildingContact>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FireballBirth {
    Impact,
    Ash,
}

/// Evaluate against an immutable arena, then publish just the current row.
/// The caller synchronizes the spatial chains after committing movement.
pub(in crate::native_world) struct FireballUpdate {
    row: Option<(usize, FireballProjectileRow)>,
    step: FireballStep,
}

impl FireballUpdate {
    pub(in crate::native_world) fn apply(self, objects: &mut WorldObjectState) -> FireballStep {
        if let Some((index, projectile)) = self.row {
            if self.step.reflection.is_some() {
                let slot = projectile.source_entity_index;
                objects
                    .source_owner
                    .insert(slot, projectile.owner_entity_index);
                objects.source_rng.insert(slot, projectile.entity_rng);
            }
            objects.fireball_projectiles[index] = projectile;
        }
        self.step
    }
}

impl WorldObjectState {
    /// `sub_6DCA0` applies `sub_4D380` after the common Fireball constructor.
    /// Its only differences are model28 and action29 for table life >= 2.
    pub(crate) fn apply_fireball_tier_constructor(&mut self, slot: u16, tier: i8) {
        if tier >= 2
            && let Some(projectile) = self
                .fireball_projectiles
                .iter_mut()
                .find(|projectile| projectile.active && projectile.source_entity_index == slot)
        {
            projectile.source_model = 28;
            projectile.action = 29;
        }
    }

    /// Source `sub_6DCA0(..., a3=0)` / `sub_693F0` product for the ordinary
    /// public family-0 cast. Allocation, NewEvent RNG, map linkage, and the
    /// source payload are committed together; a failed map link rolls back the
    /// slot without publishing a partial row.
    pub(crate) fn spawn_fireball_projectile_with_payload(
        &mut self,
        payload: FireballProjectileLaunchPayload,
        player_speed: i16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_fireball_projectile(source_entity_index, payload, player_speed)
    }

    pub(crate) fn initialize_fireball_projectile(
        &mut self,
        source_entity_index: u16,
        payload: FireballProjectileLaunchPayload,
        player_speed: i16,
    ) -> Option<u16> {
        self.initialize_fireball_projectile_with_properties(
            source_entity_index,
            payload,
            player_speed,
            0,
            crate::level_definition::FIREBALL_PROPERTIES,
        )
    }

    pub(crate) fn initialize_fireball_projectile_with_properties(
        &mut self,
        source_entity_index: u16,
        payload: FireballProjectileLaunchPayload,
        player_speed: i16,
        source_life: u8,
        properties: crate::level_definition::FireballProperties,
    ) -> Option<u16> {
        let entity_rng = self.new_event_rng(source_entity_index);
        let flight = rules::ProjectileFlight::launch(
            properties,
            payload.position,
            payload.yaw & 0x07ff,
            payload.pitch & 0x07ff,
            rules::LaunchSpeed::Inherit(player_speed),
        );
        let projectile = FireballProjectileRow {
            origin: payload.origin,
            visual_index: properties.render_index,
            collision_axes: None,
            source_entity_index,
            entity_rng,
            owner_entity_index: payload.source_id_entity_index,
            holder_entity_index: payload.holder_entity_index,
            source_subspell_index: payload.source_subspell_index,
            source_mana: payload.source_mana,
            source_class: FIREBALL_PROJECTILE_CLASS,
            source_model: if source_life >= 2 {
                28
            } else {
                FIREBALL_PROJECTILE_MODEL
            },
            action: if source_life >= 2 { 29 } else { 0 },
            payload: i32::from(payload.source_subspell_index),
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            position: flight.position,
            axis_position: payload.axis_position,
            yaw: flight.yaw,
            pitch: flight.pitch,
            roll: flight.yaw,
            fov: flight.pitch,
            actual_speed: flight.speed,
            minimum_speed: properties.projectile_speed,
            life: flight.life,
            max_life: flight.life,
            dword_0x10: payload.source_dword_0x10,
            target_source_entity_index: payload.target_source_entity_index,
            target_class: payload.target_class,
            target_model: payload.target_model,
            acquisition_attempted: !matches!(
                payload.origin,
                FireballProjectileOrigin::PlayerSpell
                    | FireballProjectileOrigin::Firefly
                    | FireballProjectileOrigin::Dragon
                    | FireballProjectileOrigin::Wyvern
                    | FireballProjectileOrigin::Creature18
                    | FireballProjectileOrigin::Creature21
                    | FireballProjectileOrigin::Cymmerian
                    | FireballProjectileOrigin::FinalBoss
                    | FireballProjectileOrigin::Creature27
            ),
            threat_accounted: false,
            control_flags: 0,
            source_word_2c: 0,
            phase: source_entity_index as u8,
            active: true,
            drawing_disabled: false,
        };
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: payload.position.x,
                y: payload.position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.source_owner
            .insert(source_entity_index, payload.source_id_entity_index);
        self.fireball_projectiles.push(projectile);
        Some(source_entity_index)
    }

    pub(crate) fn initialize_eruption_projectile(
        &mut self,
        slot: u16,
        position: Position,
        yaw: i16,
        destination: Position,
        owner: u16,
        holder: u16,
    ) -> Option<u16> {
        let slot = self.initialize_fireball_projectile(
            slot,
            FireballProjectileLaunchPayload {
                origin: FireballProjectileOrigin::Eruption,
                position,
                yaw,
                pitch: -386,
                axis_position: destination,
                source_id_entity_index: owner,
                holder_entity_index: holder,
                source_subspell_index: 100,
                source_mana: 50,
                source_dword_0x10: 0,
                target_source_entity_index: 0,
                target_class: 0,
                target_model: 0,
            },
            0,
        )?;
        self.fireball_projectiles
            .iter_mut()
            .find(|row| row.source_entity_index == slot)?
            .life = 1;
        Some(slot)
    }

    /// Source `sub_1CC20` applies `sub_5EF70` to the bound player only after
    /// the creature's NewEvent allocation succeeds. Keep that target-side
    /// entity write beside the shared projectile constructor so callers
    /// cannot publish feedback for a failed allocation.
    pub(crate) fn apply_creature_fireball_target_feedback(
        imported_entities: &mut [EntitySnapshot],
        target_entity_index: u16,
    ) -> bool {
        let Some(target) = imported_entities
            .get_mut(usize::from(target_entity_index))
            .filter(|target| target.index != 0 && target.class == 3 && target.model == 0)
        else {
            return false;
        };
        target.apply_source_sub_5ef70();
        true
    }

    /// Submit one source-shaped Fireball damage mailbox write. The target is
    /// resolved by class/model and live map relation at write time, and
    /// ordinary area writer accumulates two distinct hits before the Bee
    /// callback. The impact's own callback latch prevents duplicate pulses;
    /// the victim mailbox must not discard a second producer's hit.
    pub(crate) fn submit_authored_bee_damage(
        &mut self,
        target_slot: u16,
        damage: i32,
        attacker: u16,
    ) -> bool {
        if damage <= 0 || attacker == 0 || !self.map_chains.is_linked(target_slot) {
            return false;
        }
        let Some(bee) = self.bee_creatures.iter_mut().find(|bee| {
            bee.active
                && bee.drawing_enabled
                && bee.life >= 0
                && bee.source_entity_index == target_slot
                && bee.entity_id != attacker
                && bee.source_class == 5
                && bee.model == 2
        }) else {
            return false;
        };
        crate::combat::actors::DamageMailboxMut::new(
            &mut bee.pending_damage,
            &mut bee.pending_attacker_entity_index,
        )
        .submit(
            damage,
            attacker,
            crate::combat::actors::DamageWriter::Ordinary,
        );
        true
    }

    pub(in crate::native_world) fn evaluate_fireball(
        &self,
        source_slot: u16,
        terrain: &SessionTerrain,
        imported_entities: &[EntitySnapshot],
        views: Option<&crate::native_world::effects::FireballViews<'_>>,
        initial_capture: bool,
        frozen_targets: Option<&[FireballGuidanceTarget]>,
    ) -> std::result::Result<FireballUpdate, String> {
        let imported_targets;
        let guidance_targets = match frozen_targets {
            Some(targets) => targets,
            None => {
                imported_targets = self.fireball_guidance_targets(imported_entities)?;
                &imported_targets
            }
        };
        let collision_targets = if views.is_none() {
            self.fireball_collision_targets(imported_entities)
        } else {
            Vec::new()
        };
        let Some(projectile_index) = self.fireball_projectiles.iter().position(|projectile| {
            projectile.active && projectile.source_entity_index == source_slot
        }) else {
            return Ok(FireballUpdate {
                row: None,
                step: FireballStep {
                    captured_holder: None,
                    accuracy: None,
                    live: false,
                    impact_slot: None,
                    reflection: None,
                    pending_birth: None,
                    direct_hit_owner: None,
                    direct_hit_family: None,
                    collision_target: None,
                    incoming_velocity: None,
                    voxel_contact: None,
                },
            });
        };
        let update = |row, step| FireballUpdate {
            row: Some((projectile_index, row)),
            step,
        };
        let mut projectile = self.fireball_projectiles[projectile_index];
        let source_fireball =
            projectile.source_class == 9 && matches!(projectile.source_model, 0 | 28);

        if matches!(
            projectile.origin,
            FireballProjectileOrigin::Firefly
                | FireballProjectileOrigin::Dragon
                | FireballProjectileOrigin::Worm
        ) && projectile.target_source_entity_index != 0
        {
            let target_position = if let Some(views) = views {
                views.target_position(projectile.target_source_entity_index)?
            } else {
                imported_entities
                    .get(usize::from(projectile.target_source_entity_index))
                    .filter(|target| {
                        target.active
                            && target.life >= 0
                            && target.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
                    })
                    .map(|target| target.position)
            };
            if let Some(position) = target_position {
                let (_, desired_pitch) = projectile_guidance_angles(projectile.position, position);
                projectile.roll = projectile.yaw;
                projectile.fov = desired_pitch;
                projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                    projectile.pitch,
                    desired_pitch,
                    FIREFLY_FIREBALL_PITCH_TURN_LIMIT,
                )) & 0x07ff;
            }
        } else if matches!(
            projectile.origin,
            FireballProjectileOrigin::Wyvern
                | FireballProjectileOrigin::Creature18
                | FireballProjectileOrigin::Creature21
                | FireballProjectileOrigin::Cymmerian
                | FireballProjectileOrigin::FinalBoss
                | FireballProjectileOrigin::Creature27
        ) && projectile.target_source_entity_index != 0
        {
            // Source24510/1D460 bind descriptor61 (113/113); source1CC20 binds
            // descriptor65 (0/22). sub65610 follows the bound fixed address.
            let (yaw_turn, pitch_turn) = match projectile.origin {
                FireballProjectileOrigin::Wyvern | FireballProjectileOrigin::Creature18 => {
                    (113, 113)
                }
                FireballProjectileOrigin::FinalBoss => (17, 22),
                FireballProjectileOrigin::Creature27 => (
                    crate::world::effects::MODEL27_GUIDANCE.yaw_turn,
                    crate::world::effects::MODEL27_GUIDANCE.pitch_turn,
                ),
                _ => (0, 22),
            };
            let target_position = if let Some(views) = views {
                views.target_position(projectile.target_source_entity_index)?
            } else {
                guidance_targets
                    .iter()
                    .find(|target| target.source_slot == projectile.target_source_entity_index)
                    .map(|target| target.top_position)
                    .or_else(|| {
                        imported_entities
                            .get(usize::from(projectile.target_source_entity_index))
                            .map(|target| {
                                crate::native_world::guided_projectile::centre(
                                    target.position,
                                    target.model,
                                    target.array_yaw(),
                                )
                            })
                    })
            };
            if let Some(target_position) = target_position {
                (projectile.roll, projectile.fov) =
                    projectile_guidance_angles(projectile.position, target_position);
                projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                    projectile.yaw,
                    projectile.roll,
                    yaw_turn,
                )) & 2047;
                projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                    projectile.pitch,
                    projectile.fov,
                    pitch_turn,
                )) & 2047;
            }
        } else if projectile.target_source_entity_index == 0 {
            if !projectile.acquisition_attempted {
                projectile.acquisition_attempted = true;
                let mut best = None;
                let mut best_score = u32::MAX;
                for target in guidance_targets.iter().copied() {
                    let mut target = target;
                    if let Some(views) = views {
                        let Some(current) = views.get(
                            target.source_slot,
                            "Fireball acquisition address is outside arena",
                        )?
                        else {
                            continue;
                        };
                        if current.class == 3 && current.control_flags & 0x20 != 0 {
                            continue;
                        }
                        target.source_id = current.source_id;
                        target.class = current.class;
                        target.model = current.model;
                        target.stage_mode = current.relations.stage_mode.unwrap_or(0);
                        target.parent_entity_index = current.relations.parent.unwrap_or(0);
                        target.top_position = if current.model == 2 {
                            current.position
                        } else {
                            let shape = current.collision.ok_or_else(|| {
                                format!(
                                    "Fireball acquisition target {} lacks current source axes",
                                    target.source_slot
                                )
                            })?;
                            crate::native_world::guided_projectile::centre(
                                current.position,
                                current.model,
                                shape.vertical_offset,
                            )
                        };
                    }
                    if !target.can_be_acquired_by(projectile.owner_entity_index)
                        || !fireball_target_selector_matches(
                            &projectile,
                            target.class,
                            target.model,
                        )
                    {
                        continue;
                    }
                    let Some(score) = projectile_target_score(
                        projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        target.top_position,
                    ) else {
                        continue;
                    };
                    if score < best_score {
                        best = Some(target);
                        best_score = score;
                    }
                }
                if let Some(target) = best {
                    projectile.target_source_entity_index = target.source_slot;
                    (projectile.roll, projectile.fov) =
                        projectile_guidance_angles(projectile.position, target.top_position);
                    projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                        projectile.yaw,
                        projectile.roll,
                        FIREBALL_INITIAL_YAW_TURN_LIMIT,
                    )) & 0x07ff;
                    projectile.pitch = projectile.fov;
                } else {
                    projectile.roll = projectile.yaw;
                    projectile.fov = projectile.pitch;
                }
            }
        } else if source_fireball {
            let position = if let Some(views) = views {
                views.target_position(projectile.target_source_entity_index)?
            } else {
                imported_entities
                    .get(usize::from(projectile.target_source_entity_index))
                    .map(|row| {
                        crate::native_world::guided_projectile::centre(
                            row.position,
                            row.model,
                            row.array_yaw(),
                        )
                    })
            };
            if let Some(position) = position {
                (projectile.roll, projectile.fov) =
                    projectile_guidance_angles(projectile.position, position);
                projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                    projectile.yaw,
                    projectile.roll,
                    if initial_capture {
                        FIREBALL_INITIAL_YAW_TURN_LIMIT
                    } else {
                        FIREBALL_HOMING_YAW_TURN_LIMIT
                    },
                )) & 0x07ff;
                projectile.pitch = if initial_capture {
                    projectile.fov
                } else {
                    projectile.pitch.wrapping_add(turn_toward(
                        projectile.pitch,
                        projectile.fov,
                        FIREBALL_HOMING_PITCH_TURN_LIMIT,
                    )) & 0x07ff
                };
                if initial_capture {
                    projectile.acquisition_attempted = true;
                }
            }
        } else if let Some(target) = guidance_targets
            .iter()
            .find(|target| target.source_slot == projectile.target_source_entity_index)
        {
            (projectile.roll, projectile.fov) =
                projectile_guidance_angles(projectile.position, target.top_position);
            projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                projectile.yaw,
                projectile.roll,
                FIREBALL_HOMING_YAW_TURN_LIMIT,
            )) & 0x07ff;
            projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                projectile.pitch,
                projectile.fov,
                FIREBALL_HOMING_PITCH_TURN_LIMIT,
            )) & 0x07ff;
        }

        // sub_65C20 (model0/28) retains inherited speed. The distinct
        // sub_65820 routes ease speed before movement.
        if !source_fireball {
            let speed_delta =
                i32::from(projectile.minimum_speed) - i32::from(projectile.actual_speed);
            projectile.actual_speed = projectile
                .actual_speed
                .wrapping_add((2 * speed_delta.signum()) as i16);
        }
        let previous_position = rules::ProjectileFlight::advance(
            &mut projectile.position,
            projectile.yaw,
            projectile.pitch,
            projectile.actual_speed,
        );
        let incoming_velocity = crate::voxel_world::Point {
            x: i32::from(projectile.position.x.wrapping_sub(previous_position.x) as i16),
            y: i32::from(projectile.position.y.wrapping_sub(previous_position.y) as i16),
            z: i32::from(projectile.position.z.wrapping_sub(previous_position.z)),
        };
        // Both sub_65C20 and sub_65820 publish the attempted endpoint before
        // collision handling; a later redirect does not replace its XY.
        terrain.set_source_predicted_position(projectile.position);

        let projectile_shape = projectile.collision_shape();
        let offsets = if views.is_some() {
            crate::native_world::guided_projectile::collision_search_offsets(
                projectile_shape.half_width,
            )
        } else {
            source_search_offsets(1)
        };
        let candidates = source_map_search_slots(&self.map_chains, projectile.position, &offsets);
        let mut current_hit_position = None;
        let mut collision_slot = if let Some(views) = views {
            let mut hit = None;
            for candidate_slot in candidates {
                let Some(target) =
                    views.get(candidate_slot, "Fireball map candidate is outside arena")?
                else {
                    continue;
                };
                if target.control_flags & 8 == 0
                    || target.source_id == projectile.owner_entity_index
                    || terrain.voxelized_building(
                        candidate_slot,
                        self.slot_generation(candidate_slot),
                        target.class,
                        target.model,
                    )
                    || !fireball_target_selector_matches(&projectile, target.class, target.model)
                {
                    continue;
                }
                let shape = target.collision.ok_or_else(|| {
                    format!(
                        "Fireball collision target {candidate_slot} lacks current source axes: \
                         target={target:?}, current={:?}, projectile={source_slot}/{} \
                         origin={:?} selector={}/{} owner={}",
                        self.live_arena_cursor_row(candidate_slot),
                        self.slot_generation(source_slot),
                        projectile.origin,
                        projectile.target_class,
                        projectile.target_model,
                        projectile.owner_entity_index,
                    )
                })?;
                if rules::overlaps(
                    projectile.position,
                    projectile_shape,
                    target.position,
                    shape,
                    rules::OverlapArithmetic::Promoted,
                ) {
                    // sub_65820 temporarily raises the victim by its source
                    // array.yaw (except model2) before copying its position.
                    current_hit_position = Some(crate::native_world::guided_projectile::centre(
                        target.position,
                        target.model,
                        shape.vertical_offset,
                    ));
                    hit = Some(candidate_slot);
                    break;
                }
            }
            hit
        } else {
            candidates.into_iter().find(|candidate_slot| {
                collision_targets.iter().any(|candidate| {
                    candidate.source_slot == *candidate_slot
                        && candidate.source_id != projectile.owner_entity_index
                        && !terrain.voxelized_building(
                            candidate.source_slot,
                            self.slot_generation(candidate.source_slot),
                            candidate.class,
                            candidate.model,
                        )
                        && fireball_target_selector_matches(
                            &projectile,
                            candidate.class,
                            candidate.model,
                        )
                        && rules::overlaps(
                            projectile.position,
                            projectile_shape,
                            candidate.position,
                            crate::combat::area::Shape {
                                half_width: candidate.half_width,
                                half_depth: candidate.half_width,
                                vertical_offset: candidate.vertical_offset,
                                half_height: candidate.half_height,
                            },
                            rules::OverlapArithmetic::Wrapping,
                        )
                })
            })
        };

        // Preserve source actor selection/reflection. A voxel wall can only
        // obstruct the prefix up to that selected semantic hit, never a wall
        // behind the victim. Outside voxel mode this returns None verbatim.
        let semantic_hit = current_hit_position
            .or_else(|| {
                collision_slot.and_then(|slot| {
                    collision_targets
                        .iter()
                        .find(|target| target.source_slot == slot)
                        .map(|target| target.position)
                })
            })
            .unwrap_or(projectile.position);
        let voxel_contact = terrain
            .voxel_building_contact(
                previous_position,
                semantic_hit,
                i32::from(projectile_shape.half_width.max(projectile_shape.half_depth)),
                i32::from(projectile_shape.half_height),
                i32::from(projectile_shape.vertical_offset),
            )
            .map_err(|error| error.to_string())?;
        if let Some(contact) = voxel_contact {
            collision_slot = None;
            current_hit_position = Some(contact.projectile_position);
        }
        let mut terminal = collision_slot.is_some() || voxel_contact.is_some();
        if let Some(target) = collision_slot
            .and_then(|slot| imported_entities.get(usize::from(slot)))
            .filter(|target| {
                target.active
                    && target.control_flags & 0x8010 != 0
                    && (views.is_none() || self.live_arena_cursor_row(target.index).is_none())
            })
        {
            use crate::spells::support::{
                ReboundProjectile, ReboundSpread, ReboundTarget, reflect_projectile,
            };
            // All products of this flyer callback deliver class10/model0,
            // one of sub_68740's explicitly reflectable source products.
            let mut reflected = ReboundProjectile {
                owner: projectile.owner_entity_index,
                target: projectile.target_source_entity_index,
                position: projectile.position,
                yaw: projectile.yaw,
                pitch: projectile.pitch,
                roll: projectile.roll,
                fov: projectile.fov,
                damage: projectile.source_subspell_index,
                mana: projectile.source_mana,
                life: i32::from(projectile.life),
                max_life: i32::from(projectile.max_life),
                rng: projectile.entity_rng,
            };
            if let Some(mana_after) = reflect_projectile(
                &mut reflected,
                ReboundTarget {
                    source_id: target.source_id,
                    flags: target.control_flags,
                    mana: target.mana,
                    position: target.position,
                    fov: target.array_fov(),
                },
                ReboundSpread::Narrow,
            ) {
                projectile.owner_entity_index = reflected.owner;
                projectile.target_source_entity_index = reflected.target;
                // sub_68740 refreshes the target selectors from the current
                // former-owner address after reversing the ownership link.
                let former_owner = imported_entities
                    .get(usize::from(reflected.target))
                    .ok_or("reflected Fireball former owner is outside the source arena")?;
                projectile.target_class = former_owner.class;
                projectile.target_model = former_owner.model;
                projectile.position = reflected.position;
                projectile.yaw = reflected.yaw;
                projectile.pitch = reflected.pitch;
                projectile.roll = reflected.roll;
                projectile.fov = reflected.fov;
                projectile.source_subspell_index = reflected.damage;
                projectile.payload = i32::from(reflected.damage);
                projectile.life = reflected.life as i16;
                projectile.entity_rng = reflected.rng;
                return Ok(update(
                    projectile,
                    FireballStep {
                        captured_holder: None,
                        accuracy: None,
                        live: true,
                        impact_slot: None,
                        pending_birth: None,
                        direct_hit_owner: None,
                        direct_hit_family: None,
                        collision_target: None,
                        incoming_velocity: Some(incoming_velocity),
                        voxel_contact: None,
                        reflection: Some(crate::native_world::support_spells::ReboundReflection {
                            target_slot: target.index,
                            mana_after,
                        }),
                    },
                ));
            }
        }
        if let Some(position) = current_hit_position {
            projectile.position = position;
        } else if let Some(target_slot) = collision_slot
            && let Some(target) = collision_targets
                .iter()
                .find(|target| target.source_slot == target_slot)
        {
            projectile.position = target.position;
        } else {
            // The no-target terrain probe always writes scratch Z, even when
            // the flyer remains airborne. Cave ceiling evaluation replaces it
            // only when the ground comparison did not already short-circuit.
            let probe = rules::probe_terrain(
                terrain,
                projectile.position,
                rules::TerrainContact::Body {
                    half_height: projectile_shape.half_height,
                },
            );
            terrain.set_source_predicted_position(Position {
                z: probe.reference_height,
                ..projectile.position
            });
            if let Some(height) = probe.contact_height {
                // sub_65C20 restores the pre-move XY; sub_65820 retains moved XY.
                if source_fireball {
                    projectile.position = previous_position;
                }
                projectile.position.z = height;
                if terrain.material_mask(projectile.position) == 1 {
                    return Ok(update(
                        projectile,
                        FireballStep {
                            captured_holder: None,
                            accuracy: None,
                            live: true,
                            impact_slot: None,
                            reflection: None,
                            pending_birth: Some(FireballBirth::Ash),
                            direct_hit_owner: None,
                            direct_hit_family: None,
                            collision_target: None,
                            incoming_velocity: Some(incoming_velocity),
                            voxel_contact: None,
                        },
                    ));
                }
                terminal = true;
            } else {
                terminal = rules::age(&mut projectile.life, rules::LifetimeBoundary::Negative);
            }
        }

        if !terminal {
            return Ok(update(
                projectile,
                FireballStep {
                    captured_holder: None,
                    accuracy: None,
                    live: true,
                    impact_slot: None,
                    reflection: None,
                    pending_birth: None,
                    direct_hit_owner: None,
                    direct_hit_family: None,
                    collision_target: None,
                    incoming_velocity: Some(incoming_velocity),
                    voxel_contact: None,
                },
            ));
        }

        Ok(update(
            projectile,
            FireballStep {
                captured_holder: None,
                accuracy: None,
                live: true,
                impact_slot: None,
                reflection: None,
                pending_birth: Some(FireballBirth::Impact),
                direct_hit_owner: collision_slot.map(|_| projectile.owner_entity_index),
                direct_hit_family: None,
                collision_target: collision_slot,
                incoming_velocity: Some(incoming_velocity),
                voxel_contact,
            },
        ))
    }

    /// Source `sub_57F20` reclaim for hidden class-9/model-0 Fireballs.  The
    /// callback leaves the disabled row linked for the remainder of the pass;
    /// only this next source boundary unlinks it and returns its slot.
    pub(crate) fn reclaim_fireball_rows_at_source_boundary(&mut self) {
        let reclaimed = self
            .fireball_projectiles
            .iter()
            .filter(|projectile| !projectile.active && projectile.drawing_disabled)
            .map(|projectile| (projectile.source_entity_index, projectile.entity_rng))
            .collect::<Vec<_>>();
        self.fireball_projectiles
            .retain(|projectile| projectile.active || !projectile.drawing_disabled);
        for (slot, entity_rng) in reclaimed {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.source_owner.remove(&slot);
            self.release_slot(slot, Some(entity_rng));
        }
    }
}
