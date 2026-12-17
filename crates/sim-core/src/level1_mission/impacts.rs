//! Opening mission impact, ground-fire, and splash callbacks.

use crate::campaign::mc2_rules::effects::{
    GROUND_FIRE_COLLISION_HALF_HEIGHT, GROUND_FIRE_COLLISION_HALF_WIDTH,
    GROUND_FIRE_COLLISION_VERTICAL_OFFSET, GROUND_FIRE_MODEL, WATER_SPLASH_MODEL,
    WATER_SPLASH_SOUND,
};
use crate::campaign::mc2_rules::player::{
    PLAYER_COLLISION_HALF_HEIGHT, PLAYER_COLLISION_HALF_WIDTH, PLAYER_COLLISION_VERTICAL_OFFSET,
};
use crate::campaign::mc2_rules::scenery::{
    CHECKPOINT_SMOKE_FIRST_RENDER_INDEX, CHECKPOINT_SMOKE_LAST_RENDER_INDEX, CHECKPOINT_SMOKE_MODEL,
};
use crate::campaign::source_record::SOURCE_DISABLED_FLAG;
use crate::combat::actors::{DamageMailboxMut, DamageWriter};
use crate::combat::collision::{
    distance_3d_wrapped, source_entities_overlap, source_entities_overlap_xy,
    squared_wrapping_xy_distance,
};
use crate::{FlightState, FlightWorld, legacy_sqrt, move_entity};

use super::actors::{Level1ActorKind, Level1BuildingMailbox};
use super::ambient::Level1AmbientEntity;
use super::events::Level1MissionEvent;
use super::source_pool::SourceOccupant;
use crate::campaign::source_rng::GlobalRngSite;
use super::{
    Level1MissionState, low_u16, mark_class10_action00_first_eligible_sound,
    mark_water_splash_action05_first_update, next_rng16,
};
use crate::spells::castle::source::{
    CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT, CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
    CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
};
use crate::spells::fireball::{
    FIREBALL_IMPACT_CLASS, FIREBALL_IMPACT_COLLISION_HALF_HEIGHT,
    FIREBALL_IMPACT_COLLISION_HALF_WIDTH, FIREBALL_IMPACT_COLLISION_VERTICAL_OFFSET,
    FireballImpact,
};
use crate::spells::possession::{
    POSSESSION_ATTRACTION_MAX_SPEED, POSSESSION_ATTRACTION_MODEL,
    POSSESSION_IMPACT_ANIMATION_LIMIT, POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
    POSSESSION_IMPACT_COLLISION_HALF_WIDTH, POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
    POSSESSION_IMPACT_MODEL, POSSESSION_STRONG_IMPACT_MODEL, POSSESSION_STRONG_IMPACT_PAYLOAD,
};
use crate::world::mana::{
    MANA_CARRIER_COLLISION_HALF_HEIGHT, MANA_CARRIER_COLLISION_HALF_WIDTH,
    MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
};

impl FireballImpact {
    pub(super) const fn source_occupant(self) -> SourceOccupant {
        if self.model == WATER_SPLASH_MODEL {
            SourceOccupant::WaterSplash(self.id)
        } else if self.model == POSSESSION_IMPACT_MODEL {
            SourceOccupant::PossessionImpact(self.id)
        } else if self.model == GROUND_FIRE_MODEL {
            SourceOccupant::GroundFire(self.id)
        } else if self.model == POSSESSION_ATTRACTION_MODEL {
            SourceOccupant::PossessionAttraction(self.id)
        } else if self.model == POSSESSION_STRONG_IMPACT_MODEL {
            SourceOccupant::StrongPossessionImpact(self.id)
        } else if self.model == CHECKPOINT_SMOKE_MODEL {
            SourceOccupant::CheckpointSmoke(self.id)
        } else {
            SourceOccupant::FireballImpact(self.id)
        }
    }
}

impl Level1MissionState {
    pub(super) fn step_impact_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
    ) {
        let mut player_damage = Vec::new();
        let mut castle_damage = Vec::new();
        let mut carrier_damage = Vec::new();
        let possession_building_targets = self.initial_possession_targets.clone();
        let possession_sphere_targets = self
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active)
            .copied()
            .collect::<Vec<_>>();
        let mut possession_building_mailboxes = Vec::new();
        let mut possession_sphere_mailboxes = Vec::new();
        let mut ground_fire_smoke_spawns = Vec::new();
        let mut ground_fire_light_updates = Vec::new();
        let mut pending_ambient_loop_5_distance = self.pending_ambient_loop_5_distance;
        let auxiliary_source_order = self
            .arena
            .targeting
            .class_10_auxiliary()
            .collect::<Vec<_>>();
        let castle_collision = self
            .castle_exists
            .then_some((self.castle_source_entity_index, self.castle_position));
        let carrier_collision = self
            .mana_carrier
            .as_ref()
            .copied()
            .filter(|carrier| carrier.active && carrier.life >= 0);
        for impact in &mut self.impacts {
            if impact.source_entity_index != source_slot {
                continue;
            }
            if !impact.active {
                continue;
            }
            let ground_fire = impact.model == GROUND_FIRE_MODEL;
            let possession_impact = matches!(
                impact.model,
                POSSESSION_IMPACT_MODEL | POSSESSION_STRONG_IMPACT_MODEL
            );
            if ground_fire {
                let old_life = impact.life_ticks;
                impact.life_ticks = impact.life_ticks.wrapping_sub(1);
                if old_life < 0 {
                    // sub_31760 disables first, still applies its damage
                    // pulse, and returns without terrain/particle work.
                    impact.active = false;
                } else {
                    let distance =
                        i32::try_from(distance_3d_wrapped(impact.position, player.position))
                            .expect("Level 1 ground-fire/player distance fits i32");
                    let current_distance =
                        pending_ambient_loop_5_distance.unwrap_or(player.ambient_loop_5_distance);
                    if distance <= current_distance {
                        pending_ambient_loop_5_distance = Some(distance);
                    }
                    if impact.life_ticks < 12 {
                        if impact.phase > 0 {
                            impact.phase = impact.phase.wrapping_sub(1);
                            impact.external_target_entity_index =
                                impact.external_target_entity_index.wrapping_sub(1);
                            impact.entity_rng = next_rng16(impact.entity_rng);
                            self.arena.slots[usize::from(impact.source_entity_index)].entity_rng =
                                impact.entity_rng;
                            if impact.entity_rng % 7 == 0 {
                                ground_fire_smoke_spawns.push((
                                    impact.source_entity_index,
                                    impact.owner_entity_index,
                                    impact.position,
                                ));
                            }
                        }
                    } else if impact.phase <= 6 {
                        impact.phase = impact.phase.wrapping_add(1);
                        impact.external_target_entity_index =
                            impact.external_target_entity_index.wrapping_add(1);
                    }
                    impact.position.z = world
                        .ground_height(impact.position)
                        .wrapping_add(impact.vertical_velocity);
                    if world.material_mask(impact.position) == 1 {
                        impact.active = false;
                    }
                }
                ground_fire_light_updates.push((
                    impact.source_entity_index,
                    impact.position,
                    impact.active,
                ));
            } else if possession_impact {
                // Both `PossesHitMana_320E0` and `sub_32120` increment
                // dword 0x10 before their signed `life-- < 0` terminal test.
                // The terminal dispatch therefore advances the phase even
                // though it disables without writing a mailbox.
                impact.phase = impact.phase.wrapping_add(1);
                impact.life_ticks = impact.life_ticks.wrapping_sub(1);
                if impact.life_ticks < -1 {
                    impact.active = false;
                    continue;
                }
                if impact.animation_frame < POSSESSION_IMPACT_ANIMATION_LIMIT {
                    impact.animation_frame = impact.animation_frame.wrapping_add(1);
                }
            } else {
                impact.life_ticks = impact.life_ticks.wrapping_sub(1);
                if impact.life_ticks < -1 {
                    impact.active = false;
                    continue;
                }
            }
            if impact.model == CHECKPOINT_SMOKE_MODEL {
                // `sub_32160`: rise at a clamped 64..128 rate, drift for the
                // first fifteen phases, grow through parameter rows 67..74,
                // then contract during the final six life ticks.
                impact.vertical_velocity = impact.vertical_velocity.wrapping_sub(4).clamp(64, 128);
                impact.position.z = impact.position.z.wrapping_add(impact.vertical_velocity);
                let ground = world.ground_height(impact.position);
                if impact.position.z < ground {
                    impact.position.z = ground;
                }
                let phase = impact.external_target_entity_index.wrapping_add(1);
                impact.external_target_entity_index = phase;
                if phase < 16 {
                    move_entity(
                        &mut impact.position,
                        0,
                        0,
                        i16::try_from(impact.payload).expect("checkpoint smoke speed fits i16"),
                    );
                    impact.payload = impact.payload.wrapping_sub(52).clamp(30, 1_024);
                    if phase & 1 == 0
                        && u16::from(impact.animation_frame) < CHECKPOINT_SMOKE_LAST_RENDER_INDEX
                    {
                        impact.animation_frame = impact.animation_frame.wrapping_add(1);
                    }
                }
                if impact.life_ticks < 6
                    && u16::from(impact.animation_frame) > CHECKPOINT_SMOKE_FIRST_RENDER_INDEX
                {
                    impact.animation_frame = impact.animation_frame.wrapping_sub(1);
                }
                continue;
            }
            if impact.model == POSSESSION_IMPACT_MODEL {
                // `PossesHitMana_320E0` increments the phase and uses the
                // source `life-- < 0` condition. Starting at 8, the particle
                // update therefore runs for phases 1 through 9.  Every live
                // update executes `sub_112D0(entity, 0)`; the target consumes
                // this mailbox only when its own source slot dispatches.
                for target in possession_building_targets.iter().filter(|target| {
                    target.active
                        && source_entities_overlap(
                            impact.position,
                            POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                            POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                            POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                            target.position,
                            target.collision_half_width,
                            target.collision_vertical_offset,
                            target.collision_half_height,
                        )
                }) {
                    possession_building_mailboxes.push((
                        target.entity_index,
                        impact.owner_entity_index,
                        0,
                    ));
                }
                for sphere in possession_sphere_targets.iter().copied().filter(|sphere| {
                    sphere.overlaps_source_axes(
                        impact.position,
                        POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                        POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                        POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                        POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                    )
                }) {
                    possession_sphere_mailboxes.push((
                        sphere.source_entity_index,
                        impact.owner_entity_index,
                        0,
                    ));
                }
                continue;
            }
            if impact.model == POSSESSION_ATTRACTION_MODEL {
                let radius_squared = impact.payload.cast_unsigned();
                for source_entity_index in &auxiliary_source_order {
                    let Some(sphere) = self.mana_spheres.iter_mut().find(|sphere| {
                        sphere.active
                            && sphere.source_entity_index == *source_entity_index
                            && sphere.assigned_carrier_id == 0
                    }) else {
                        continue;
                    };
                    let distance_squared =
                        squared_wrapping_xy_distance(impact.position, sphere.position);
                    if distance_squared >= radius_squared {
                        continue;
                    }
                    let speed = i16::try_from(legacy_sqrt(distance_squared))
                        .expect("Possession attraction distance fits i16")
                        .min(POSSESSION_ATTRACTION_MAX_SPEED);
                    sphere.velocity_x = speed;
                    sphere.velocity_y = 0;
                    sphere.assigned_carrier_id = u32::from(impact.source_entity_index);
                }
                continue;
            }
            if impact.model == POSSESSION_STRONG_IMPACT_MODEL {
                // `sub_32120` reaches the same eligible-map traversal as
                // model 12, but preserves variant one in dword 0x64.
                debug_assert_eq!(impact.payload, POSSESSION_STRONG_IMPACT_PAYLOAD);
                for target in possession_building_targets.iter().filter(|target| {
                    target.active
                        && source_entities_overlap(
                            impact.position,
                            POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                            POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                            POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                            target.position,
                            target.collision_half_width,
                            target.collision_vertical_offset,
                            target.collision_half_height,
                        )
                }) {
                    possession_building_mailboxes.push((
                        target.entity_index,
                        impact.owner_entity_index,
                        1,
                    ));
                }
                for sphere in possession_sphere_targets.iter().copied().filter(|sphere| {
                    sphere.overlaps_source_axes(
                        impact.position,
                        POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                        POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                        POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                        POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                    )
                }) {
                    possession_sphere_mailboxes.push((
                        sphere.source_entity_index,
                        impact.owner_entity_index,
                        POSSESSION_STRONG_IMPACT_PAYLOAD.cast_unsigned(),
                    ));
                }
                continue;
            }
            if impact.model == WATER_SPLASH_MODEL {
                if !impact.damage_submitted {
                    mark_water_splash_action05_first_update();
                    self.events.push(Level1MissionEvent::WaterSplashed {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::WaterSplashFirstUpdate,
                        projectile_id: impact.source_projectile_id,
                        splash_id: impact.id,
                        position: impact.position,
                        sound_id: WATER_SPLASH_SOUND,
                    });
                    // The shared field is the class-10 first-update latch.
                    // Model 5 never submits damage.
                    impact.damage_submitted = true;
                }
                impact.animation_frame = impact.animation_frame.wrapping_add(1);
                continue;
            }
            if ground_fire || !impact.damage_submitted {
                let (
                    damage_collision_half_width,
                    damage_collision_vertical_offset,
                    damage_collision_half_height,
                ) = if ground_fire {
                    (
                        GROUND_FIRE_COLLISION_HALF_WIDTH,
                        GROUND_FIRE_COLLISION_VERTICAL_OFFSET,
                        GROUND_FIRE_COLLISION_HALF_HEIGHT,
                    )
                } else {
                    (
                        FIREBALL_IMPACT_COLLISION_HALF_WIDTH,
                        FIREBALL_IMPACT_COLLISION_VERTICAL_OFFSET,
                        FIREBALL_IMPACT_COLLISION_HALF_HEIGHT,
                    )
                };
                if impact.owner_entity_index != player.entity_index
                    && source_entities_overlap(
                        impact.position,
                        damage_collision_half_width,
                        damage_collision_vertical_offset,
                        damage_collision_half_height,
                        player.position,
                        PLAYER_COLLISION_HALF_WIDTH,
                        PLAYER_COLLISION_VERTICAL_OFFSET,
                        PLAYER_COLLISION_HALF_HEIGHT,
                    )
                {
                    player_damage.push((impact.payload, impact.owner_entity_index));
                }
                if let Some((castle_source_entity_index, castle_position)) = castle_collision
                    && impact.owner_entity_index != castle_source_entity_index
                    && source_entities_overlap(
                        impact.position,
                        damage_collision_half_width,
                        damage_collision_vertical_offset,
                        damage_collision_half_height,
                        castle_position,
                        CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                        CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
                        CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT,
                    )
                {
                    castle_damage.push((impact.payload, impact.owner_entity_index));
                }
                if let Some(carrier) = carrier_collision
                    && impact.owner_entity_index != carrier.owner_entity_index
                    && source_entities_overlap(
                        impact.position,
                        damage_collision_half_width,
                        damage_collision_vertical_offset,
                        damage_collision_half_height,
                        carrier.position,
                        MANA_CARRIER_COLLISION_HALF_WIDTH,
                        MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
                        MANA_CARRIER_COLLISION_HALF_HEIGHT,
                    )
                {
                    carrier_damage.push((impact.payload, impact.owner_entity_index));
                }
                for actor in &mut self.actors {
                    if actor.alive()
                        && actor.source_entity_index != impact.owner_entity_index
                        && matches!(
                            actor.kind,
                            Level1ActorKind::Archer
                                | Level1ActorKind::Firefly
                                | Level1ActorKind::MultipartHead
                                | Level1ActorKind::Tree
                        )
                        && source_entities_overlap(
                            impact.position,
                            damage_collision_half_width,
                            damage_collision_vertical_offset,
                            damage_collision_half_height,
                            actor.position,
                            actor.collision_half_width,
                            actor.collision_vertical_offset,
                            actor.collision_half_height,
                        )
                    {
                        DamageMailboxMut::new(
                            &mut actor.pending_damage,
                            &mut actor.pending_attacker,
                        )
                        .submit(
                            impact.payload,
                            impact.owner_entity_index,
                            DamageWriter::Ordinary,
                        );
                    }
                }
                for resident in self.dynamic_residents.iter_mut().filter_map(Option::as_mut) {
                    if resident.active
                        && resident.life >= 0
                        && resident.source_entity_index != impact.owner_entity_index
                        && source_entities_overlap(
                            impact.position,
                            damage_collision_half_width,
                            damage_collision_vertical_offset,
                            damage_collision_half_height,
                            resident.position,
                            resident.collision_half_width,
                            resident.collision_vertical_offset,
                            resident.collision_half_height,
                        )
                    {
                        DamageMailboxMut::new(
                            &mut resident.pending_damage,
                            &mut resident.pending_attacker,
                        )
                        .submit(
                            impact.payload,
                            impact.owner_entity_index,
                            DamageWriter::Ordinary,
                        );
                    }
                }
                for house in self.authored_houses.iter_mut().filter_map(Option::as_mut) {
                    if house.active
                        && house.entity_index != impact.owner_entity_index
                        && source_entities_overlap_xy(
                            impact.position,
                            damage_collision_half_width,
                            damage_collision_half_width,
                            house.position,
                            house.collision_half_width,
                            house.collision_half_depth,
                        )
                    {
                        let mut owner = house.pending_attacker.cast_unsigned();
                        DamageMailboxMut::new(&mut house.pending_damage, &mut owner).submit(
                            impact.payload,
                            impact.owner_entity_index,
                            DamageWriter::Ordinary,
                        );
                        house.pending_attacker = owner.cast_signed();
                    }
                }
                for segment in &mut self.multipart_segments {
                    if segment.active
                        && segment.life >= 0
                        && segment.owner_id.cast_unsigned() != impact.owner_entity_index
                        && source_entities_overlap(
                            impact.position,
                            damage_collision_half_width,
                            damage_collision_vertical_offset,
                            damage_collision_half_height,
                            segment.position,
                            segment.collision_half_width,
                            0,
                            segment.collision_half_height,
                        )
                    {
                        DamageMailboxMut::new(
                            &mut segment.pending_damage,
                            &mut segment.pending_attacker,
                        )
                        .submit(
                            impact.payload,
                            impact.owner_entity_index,
                            DamageWriter::Ordinary,
                        );
                    }
                }
                if !ground_fire {
                    mark_class10_action00_first_eligible_sound();
                    self.events.push(Level1MissionEvent::FireballImpacted {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::FireballImpact,
                        projectile_id: impact.source_projectile_id,
                        impact_id: impact.id,
                        position: impact.position,
                        sound_id: 3,
                    });
                    impact.entity_rng = next_rng16(impact.entity_rng);
                    impact.vertical_velocity = i16::try_from(impact.entity_rng % 65)
                        .expect("impact velocity fits i16")
                        - 32;
                    self.arena.slots[usize::from(impact.source_entity_index)].entity_rng =
                        impact.entity_rng;
                    impact.damage_submitted = true;
                }
            }
            if ground_fire {
                continue;
            }
            let ground = world.ground_height(impact.position);
            if impact.position.z > ground {
                impact.position.z = impact.position.z.wrapping_add(impact.vertical_velocity);
            }
            if impact.position.z <= ground {
                impact.position.z = ground;
            }
            impact.animation_frame = impact.animation_frame.wrapping_add(1);
        }
        for (parent_source_entity_index, owner_entity_index, position) in ground_fire_smoke_spawns {
            // Factory input 14 advances the global generator before NewEvent;
            // that advance survives allocation exhaustion.
            self.advance_global_rng(parent_source_entity_index, GlobalRngSite::GroundFireSmoke);
            let Some(source_entity_index) =
                self.allocate_source_slot(SourceOccupant::Ambient(u16::MAX))
            else {
                continue;
            };
            self.arena.pool.replace_occupant(
                source_entity_index,
                SourceOccupant::Ambient(source_entity_index),
            );
            let entity_rng = next_rng16(source_entity_index.wrapping_add(low_u16(self.global_rng)));
            let ambient = Level1AmbientEntity {
                source_entity_index,
                parent_entity_index: parent_source_entity_index,
                source_id: owner_entity_index,
                position,
                max_life: i32::try_from(self.global_rng % 33 + 28)
                    .expect("model-14 constructor life fits i32"),
                // sub_31760 overwrites SetSmoke4's live counter only.
                life: 15,
                control_flags: 0x0002_0004,
                // Source dword 0x10 is overwritten with 100.
                search_radius: 100,
                entity_rng,
                class: FIREBALL_IMPACT_CLASS,
                model: 14,
                action: 14,
                phase: source_entity_index.to_le_bytes()[0],
                yaw: 0,
                pitch: 30,
                fov: 25,
                vertical_velocity: 0,
                actual_speed: i16::try_from(entity_rng % 53 + 51)
                    .expect("model-14 smoke speed fits i16"),
                max_speed: 30,
                render_parameter_index: 9,
                // Source word 0x5A is advanced by two after construction.
                animation_frame: 2,
                animation_limit: 1,
                active: true,
                map_linked: true,
                last_material_effect: None,
                collision_probe_ran: false,
            };
            self.ambient_entities[usize::from(source_entity_index)] = Some(ambient);
            let record = &mut self.arena.slots[usize::from(source_entity_index)];
            record.active = true;
            record.class = FIREBALL_IMPACT_CLASS;
            record.model = 14;
            record.action = 14;
            record.phase = ambient.phase;
            record.entity_rng = 0;
            record.control_flags = ambient.control_flags;
        }
        for (damage, attacker) in player_damage {
            self.submit_player_damage(damage, attacker);
        }
        for (damage, attacker) in castle_damage {
            self.submit_castle_damage(damage, attacker);
        }
        for (damage, attacker) in carrier_damage {
            if let Some(carrier) = self.mana_carrier.as_mut().filter(|carrier| carrier.active) {
                DamageMailboxMut::new(
                    &mut carrier.pending_damage,
                    &mut carrier.pending_attacker_entity_index,
                )
                .submit(damage, attacker, DamageWriter::Ordinary);
            }
        }
        self.pending_ambient_loop_5_distance = pending_ambient_loop_5_distance;
        // `sub_84B80` samples the linked row after the complete entity pass.
        // Do not move or retire the separate light record during action 6.
        drop(ground_fire_light_updates);
        for (target_entity_index, owner_entity_index, payload) in possession_building_mailboxes {
            let mailbox = Level1BuildingMailbox {
                target_entity_index,
                owner_entity_index,
                payload,
            };
            if let Some(existing) = self
                .building_mailboxes
                .iter_mut()
                .find(|existing| existing.target_entity_index == target_entity_index)
            {
                *existing = mailbox;
            } else {
                self.building_mailboxes.push(mailbox);
            }
        }
        for (target_entity_index, owner_entity_index, payload) in possession_sphere_mailboxes {
            if let Some(sphere) = self
                .mana_spheres
                .iter_mut()
                .find(|sphere| sphere.active && sphere.source_entity_index == target_entity_index)
            {
                sphere.incoming_owner_entity_index = owner_entity_index;
                sphere.incoming_possession_payload = payload;
            }
        }
        for impact in self.impacts.iter().filter(|impact| !impact.active) {
            self.arena.pool.disable_occupant(impact.source_occupant());
            self.arena.slots[usize::from(impact.source_entity_index)].control_flags |=
                SOURCE_DISABLED_FLAG;
        }
    }
}
