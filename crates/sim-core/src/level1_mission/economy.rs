//! Opening mission mana-sphere, carrier, and pickup scheduling.

use crate::campaign::mc2_rules::effects::{DeathBurst, SOURCE_DYNAMIC_LIGHT_FLAG};
use crate::campaign::mc2_rules::pickups::{
    EXPERIENCE_SCROLL_AWARD, EXPERIENCE_SCROLL_SOUND, SPELL_JAR_REWARD_ACTION,
    SPELL_JAR_REWARD_CLASS, SPELL_JAR_REWARD_EXPERIENCE, SPELL_JAR_REWARD_GROUND_CLEARANCE,
    SPELL_JAR_REWARD_SOURCE_FAMILY_BY_LEVEL1_FAMILY, SPELL_JAR_REWARD_SPHERE_COUNT,
    SPELL_JAR_REWARD_SPHERE_LIFE,
};
use crate::campaign::mc2_rules::player::{
    PLAYER_COLLISION_HALF_HEIGHT, PLAYER_COLLISION_HALF_WIDTH, PLAYER_COLLISION_VERTICAL_OFFSET,
    PLAYER_DEATH_BURST_DYNAMIC_LIGHT_KIND, PLAYER_DEATH_BURST_DYNAMIC_LIGHT_RADIUS,
    PLAYER_DEATH_BURST_MAX_LIFE, PLAYER_DEATH_BURST_SUBSPELL_INDEX,
};
use crate::campaign::source_record::{
    SOURCE_DISABLED_FLAG, SOURCE_REPLACEABLE_FLAG, clear_source_record, merged_mana_owner,
};
use crate::combat::collision::{source_entities_overlap, wrapping_xy_distance};
use crate::ground_creature_motion::relax_to_terrain;
use crate::{
    FlightState, FlightWorld, Position, SourceAudioCallTag, heading_for_positions,
    mark_source_audio_call, move_entity,
};

use super::actors::Level1ActorKind;
use super::events::Level1MissionEvent;
use super::source_pool::SourceOccupant;
use super::{
    LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE, LEVEL1_SOURCE_DYNAMIC_LIGHTS_ENABLED, Level1MissionState,
    next_rng16,
};
use crate::renderable_map_chain::RenderableMapSeed;
use crate::spells::castle::source::CASTLE_SPELL_FAMILY;
use crate::spells::fireball::FIREBALL_SPELL_FAMILY;
use crate::spells::possession::{
    POSSESSION_ATTRACTION_MODEL, POSSESSION_SOUND, POSSESSION_SPELL_FAMILY,
};
use crate::spells::speed::SPEED_SPELL_FAMILY;
use crate::world::items::reward_source::RewardSphereLaunch;
use crate::world::mana::{
    MANA_CARRIER_ATTRACTION_RADIUS, MANA_CARRIER_ATTRACTION_SPEED,
    MANA_CARRIER_ATTRACTION_VERTICAL_STEP, MANA_CARRIER_COLLISION_HALF_HEIGHT,
    MANA_CARRIER_COLLISION_HALF_WIDTH, MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
    MANA_CARRIER_DESCENT, MANA_CARRIER_GROUND_CLEARANCE,
    MANA_SPHERE_SEARCH_OFFSETS, MANA_SPHERE_TARGET_SUPPRESSION_BIT, ManaCarrier, ManaSphere,
    mana_sphere_size_ordinal, mana_spheres_overlap,
};

impl Level1MissionState {
    #[must_use]
    pub fn mana_spheres(&self) -> &[ManaSphere] {
        &self.mana_spheres
    }

    #[must_use]
    pub fn mana_carrier(&self) -> Option<&ManaCarrier> {
        self.mana_carrier.as_ref().filter(|carrier| carrier.active)
    }

    pub(super) fn try_spawn_spell_jar_reward_sphere<W: FlightWorld>(
        &mut self,
        world: &W,
        source_entity_index: u16,
        source_position: Position,
        parent_rng: &mut u16,
    ) -> bool {
        let Some(sphere_slot) = self.allocate_mana_sphere_source() else {
            return false;
        };
        let id = u32::from(sphere_slot);
        let RewardSphereLaunch { speed, vertical_velocity, mana, particle_index, yaw } =
            RewardSphereLaunch::draw(|| {
                *parent_rng = next_rng16(*parent_rng);
                *parent_rng
            });
        // This opening-only adapter has no retained particle table. The pinned
        // jar rows 52..59/105..168 have zero speed and rotation 50*(size+1).
        let particle_height = 25 * (i16::from(mana_sphere_size_ordinal(mana)) + 1);
        let mut velocity = Position::default();
        move_entity(&mut velocity, yaw, 0, speed);
        let mut position = source_position;
        position.z = world
            .ground_height(source_position)
            .wrapping_add(SPELL_JAR_REWARD_GROUND_CLEARANCE);
        let phase = sphere_slot.to_le_bytes()[0];
        self.arena.slots[usize::from(sphere_slot)].phase = phase;
        let entity_rng = self.arena.slots[usize::from(sphere_slot)].entity_rng;
        self.mana_spheres.push(ManaSphere {
            velocity_x: velocity.x.cast_signed(),
            velocity_y: velocity.y.cast_signed(),
            vertical_velocity,
            yaw,
            roll: yaw,
            actual_speed: speed,
            max_life: SPELL_JAR_REWARD_SPHERE_LIFE,
            life: SPELL_JAR_REWARD_SPHERE_LIFE,
            particle_index,
            collision_yaw: particle_height,
            collision_pitch: 0,
            collision_roll: 0,
            collision_fov: particle_height,
            control_flags: 12 | MANA_SPHERE_TARGET_SUPPRESSION_BIT,
            ..ManaSphere::at_rest(sphere_slot, entity_rng, position, mana, 0)
        });
        self.arena.slots[usize::from(sphere_slot)].control_flags =
            12 | MANA_SPHERE_TARGET_SUPPRESSION_BIT;
        self.mana_sphere_map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: sphere_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("slot-98 sphere source slot fits the map chain");
        self.events.push(Level1MissionEvent::ManaSphereSpawned {
            sphere_id: id,
            source_entity_index,
            mana,
        });
        true
    }

    /// Dispatch class-10 action 98 (`sub_32CF0`) at its source cursor.
    ///
    /// Each of the three constructors is independent: a failed allocation
    /// consumes no parent RNG and does not prevent either later attempts or
    /// the progression tail.
    pub(super) fn update_spell_jar_reward_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_entity_index: u16,
        source_position: Position,
    ) {
        let Some(source_record) = self
            .arena
            .slots
            .get(usize::from(source_entity_index))
            .copied()
            .filter(|record| {
                record.active
                    && record.class == SPELL_JAR_REWARD_CLASS
                    && record.action == SPELL_JAR_REWARD_ACTION
            })
        else {
            return;
        };
        let mut parent_rng = source_record.entity_rng;
        for _ in 0..SPELL_JAR_REWARD_SPHERE_COUNT {
            self.try_spawn_spell_jar_reward_sphere(
                world,
                source_entity_index,
                source_position,
                &mut parent_rng,
            );
        }
        self.arena.slots[usize::from(source_entity_index)].entity_rng = parent_rng;
        if let Some(actor) = self
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == source_entity_index)
        {
            actor.entity_rng = parent_rng;
        }
        // The source's byte_0x3E bit zero suppresses only progression, not
        // the three constructor attempts above.
        if source_record.phase & 1 == 0 {
            for (source_family, amount) in SPELL_JAR_REWARD_EXPERIENCE.iter().copied().enumerate() {
                let source_family =
                    u8::try_from(source_family).expect("source spell family fits u8");
                self.spell_jar_reward_experience_order
                    .push((source_family, amount));
                if let Some(level1_family) = SPELL_JAR_REWARD_SOURCE_FAMILY_BY_LEVEL1_FAMILY
                    .iter()
                    .position(|candidate| *candidate == source_family)
                {
                    if let Some(improved_family) = self.award_spell_experience(
                        u8::try_from(level1_family).expect("Level 1 spell family fits u8"),
                        amount,
                    ) {
                        self.emit_ability_improved(improved_family, player.position);
                    }
                }
            }
        }
        let next_phase = source_record.phase.wrapping_add(1);
        self.arena.slots[usize::from(source_entity_index)].phase = next_phase;
        if let Some(actor) = self
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == source_entity_index)
        {
            actor.phase = next_phase;
        }
    }

    pub fn spawn_mana_sphere_from_death<W: FlightWorld>(
        &mut self,
        world: &W,
        source_entity_index: u16,
        position: Position,
        source_yaw: i16,
        source_rng_after_death: u16,
        mana: i32,
        owner_entity_index: u16,
    ) -> Option<u32> {
        if mana <= 0 {
            return None;
        }
        if let Some(source_record) = self.arena.slots.get_mut(usize::from(source_entity_index)) {
            source_record.entity_rng = source_rng_after_death;
        }
        if let Some(source_actor) = self
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == source_entity_index)
        {
            source_actor.entity_rng = source_rng_after_death;
        }
        let allocated = self.allocate_mana_sphere_source();
        // 36BA0 clears the current source address after NewEvent, even on
        // failure. A source-address alias reads the new sphere's defaults.
        if let Some(source_actor) = self
            .actors
            .iter_mut()
            .find(|actor| actor.source_entity_index == source_entity_index)
        {
            source_actor.owner_id = 0;
        }
        let sphere_slot = allocated?;
        let replaced_source = sphere_slot == source_entity_index;
        let (position, source_yaw, mana, owner_entity_index) = if replaced_source {
            (Position::default(), 0, 512, 0)
        } else {
            (position, source_yaw, mana, owner_entity_index)
        };
        let id = u32::from(sphere_slot);
        let sphere_rng = next_rng16(self.arena.slots[usize::from(sphere_slot)].entity_rng);
        let phase = sphere_slot as u8;
        self.arena.slots[usize::from(sphere_slot)].phase = phase;
        let yaw =
            i16::try_from((i32::from(sphere_rng % 0x71) + i32::from(source_yaw) - 56) & 0x07ff)
                .expect("Mana sphere yaw is 11-bit");
        let speed_rng = next_rng16(sphere_rng);
        self.arena.slots[usize::from(sphere_slot)].entity_rng = speed_rng;
        let speed = i16::try_from(speed_rng % 0x30 + 16).expect("Mana sphere speed fits i16");
        let mut velocity = Position::default();
        move_entity(&mut velocity, yaw, 0, speed);
        let height_above_ground = i32::from(position.z) - i32::from(world.ground_height(position));
        let vertical_velocity = (1_024 - height_above_ground).wrapping_div(8) as i16;
        self.mana_spheres.push(ManaSphere {
            velocity_x: velocity.x.cast_signed(),
            velocity_y: velocity.y.cast_signed(),
            vertical_velocity,
            yaw,
            actual_speed: speed,
            control_flags: 8,
            ..ManaSphere::at_rest(sphere_slot, speed_rng, position, mana, owner_entity_index)
        });
        self.mana_sphere_map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: sphere_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("qualified mana sphere source slot fits the map chain");
        self.events.push(Level1MissionEvent::ManaSphereSpawned {
            sphere_id: id,
            source_entity_index,
            mana,
        });
        Some(id)
    }

    /// Allocate the class-10/model-1 burst created immediately after a
    /// creature's mana conversion. Although short-lived, this allocation is
    /// part of the source slot/RNG schedule.
    ///
    /// # Panics
    ///
    /// Panics if the source allocator returns an index outside the fixed
    /// Level 1 source-slot table.
    pub fn spawn_death_burst_from_death(
        &mut self,
        source_entity_index: u16,
        position: Position,
    ) -> Option<u16> {
        let burst_slot = self.allocate_death_burst_source()?;
        let position = if burst_slot == source_entity_index {
            Position::default()
        } else {
            position
        };
        self.arena.ids[usize::from(burst_slot)] = self.arena.ids[usize::from(source_entity_index)];
        let record = &mut self.arena.slots[usize::from(burst_slot)];
        record.control_flags = (record.control_flags & 0xfffd_fff7) | SOURCE_REPLACEABLE_FLAG;
        self.arena.pool.mark_replaceable(burst_slot);
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: burst_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("death burst source slot fits the source map");
        if self
            .dynamic_lighting
            .admit(
                LEVEL1_SOURCE_DYNAMIC_LIGHTS_ENABLED,
                LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE,
                burst_slot,
                position,
                PLAYER_DEATH_BURST_DYNAMIC_LIGHT_RADIUS,
                PLAYER_DEATH_BURST_DYNAMIC_LIGHT_KIND,
                true,
            )
            .is_some()
        {
            self.arena.slots[usize::from(burst_slot)].control_flags |= SOURCE_DYNAMIC_LIGHT_FLAG;
        }
        let control_flags = self.arena.slots[usize::from(burst_slot)].control_flags;
        self.death_bursts.push(DeathBurst {
            source_entity_index: burst_slot,
            parent_entity_index: source_entity_index,
            position,
            max_life: PLAYER_DEATH_BURST_MAX_LIFE,
            life_ticks: 1,
            subspell_index: PLAYER_DEATH_BURST_SUBSPELL_INDEX,
            control_flags,
            active: true,
        });
        Some(burst_slot)
    }

    pub(super) fn update_experience_scroll_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
    ) {
        let Some(index) = self.actors.iter().position(|actor| {
            actor.source_entity_index == source_slot
                && actor.kind == Level1ActorKind::ExperienceScroll
                && actor.active
                && !actor.collected
        }) else {
            return;
        };
        let mut position = self.actors[index].position;
        position.z = world.ground_height(position);
        self.actors[index].position = position;
        let actor = self.actors[index];
        if !source_entities_overlap(
            actor.position,
            actor.collision_half_width,
            actor.collision_vertical_offset,
            actor.collision_half_height,
            player.position,
            PLAYER_COLLISION_HALF_WIDTH,
            PLAYER_COLLISION_VERTICAL_OFFSET,
            PLAYER_COLLISION_HALF_HEIGHT,
        ) {
            return;
        }
        let mut improved_families = Vec::new();
        // `UpdateScroll_59C80` adds experience first, emits sound 63, then
        // `sub_6DB50` recomputes all source families in ascending order.
        for family in [
            FIREBALL_SPELL_FAMILY,
            POSSESSION_SPELL_FAMILY,
            SPEED_SPELL_FAMILY,
            CASTLE_SPELL_FAMILY,
        ] {
            let enabled = match family {
                FIREBALL_SPELL_FAMILY => self.has_fireball,
                POSSESSION_SPELL_FAMILY => self.has_possession,
                SPEED_SPELL_FAMILY => self.has_speed_spell,
                CASTLE_SPELL_FAMILY => self.has_castle_spell,
                _ => unreachable!("fixed Level 1 experience-scroll family"),
            };
            if enabled
                && let Some(improved_family) =
                    self.award_spell_experience(family, EXPERIENCE_SCROLL_AWARD)
            {
                improved_families.push(improved_family);
            }
        }
        self.actors[index].collected = true;
        self.actors[index].active = false;
        self.actors[index].visible = false;
        mark_source_audio_call(SourceAudioCallTag::ExperienceScrollPickup);
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::ExperienceScroll,
            sound_id: EXPERIENCE_SCROLL_SOUND,
            // `GetScroll_69DB0` routes the local player's colour index through
            // `PrepareEventSound`; Level 1 player zero therefore uses the
            // sentinel/local source slot while retaining the player's
            // position for spatialisation.
            source_entity_index: 0,
            position: player.position,
            random_state: self.global_rng,
        });
        for improved_family in improved_families {
            self.emit_ability_improved(improved_family, player.position);
        }
        self.mark_allocation_pending_delete(actor.authored_index);
    }

    pub(super) fn step_mana_sphere_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player_entity_index: u16,
        source_slot: u16,
    ) {
        let Some(sphere_index) = self
            .mana_spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == source_slot)
        else {
            return;
        };
        if self.arena.slots[usize::from(source_slot)].control_flags & 0x800 != 0 {
            self.arena.slots[usize::from(source_slot)].control_flags &= !0x800;
            self.mana_spheres[sphere_index].phase =
                self.mana_spheres[sphere_index].phase.wrapping_add(1);
            return;
        }
        let owner_changed = self.mana_spheres[sphere_index].incoming_owner_entity_index != 0
            && self.mana_spheres[sphere_index].incoming_owner_entity_index
                != self.mana_spheres[sphere_index].player_entity_index;
        let assigned_attraction_position = {
            let assigned = self.mana_spheres[sphere_index].assigned_carrier_id;
            self.impacts
                .iter()
                .find(|impact| {
                    impact.active
                        && impact.model == POSSESSION_ATTRACTION_MODEL
                        && u32::from(impact.source_entity_index) == assigned
                })
                .map(|impact| impact.position)
        };
        let grounded;
        {
            let pending_owner = self.mana_spheres[sphere_index].incoming_owner_entity_index;
            if pending_owner != 0 {
                let payload = self.mana_spheres[sphere_index].incoming_possession_payload;
                self.mana_spheres[sphere_index].incoming_owner_entity_index = 0;
                self.mana_spheres[sphere_index].incoming_possession_payload = 0;
                let source_slot = usize::from(source_slot);
                let protected = self.arena.slots[source_slot].control_flags & 0x0020_0000 != 0;
                if self.mana_spheres[sphere_index].owner_entity_index != pending_owner
                    && (payload != 0 || !protected)
                {
                    self.mana_spheres[sphere_index].owner_entity_index = pending_owner;
                    self.mana_spheres[sphere_index].player_entity_index = pending_owner;
                    self.arena.slots[source_slot].control_flags &= !0x40;
                    if payload != 0 {
                        self.arena.slots[source_slot].control_flags |= 0x0020_0000;
                    }
                    mark_source_audio_call(if payload == 0 {
                        SourceAudioCallTag::ManaSphereClaimUnlatchedTransfer
                    } else {
                        SourceAudioCallTag::ManaSphereClaimFlaggedTransfer
                    });
                    self.events.push(Level1MissionEvent::ManaSphereClaimed {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::ManaSphereClaim,
                        sphere_id: self.mana_spheres[sphere_index].id,
                        owner_entity_index: pending_owner,
                        sound_id: POSSESSION_SOUND,
                    });
                }
            }

            let sphere = &mut self.mana_spheres[sphere_index];
            if sphere.assigned_carrier_id != 0 {
                if let Some(attraction_position) = assigned_attraction_position {
                    sphere.yaw =
                        i16::try_from(heading_for_positions(sphere.position, attraction_position))
                            .expect("Possession attraction heading is 11-bit");
                    let speed = sphere.velocity_x;
                    let mut velocity = Position::default();
                    move_entity(&mut velocity, sphere.yaw, 0, speed);
                    sphere.velocity_x = velocity.x.cast_signed();
                    sphere.velocity_y = velocity.y.cast_signed();
                    sphere.assigned_carrier_id = 0;
                    // Sphere action 41 consumes word 0x7A and then continues
                    // into ordinary movement during this same source turn.
                } else {
                    let carrier = self.mana_carrier.as_ref().copied().filter(|carrier| {
                        carrier.active
                            && u32::from(carrier.source_entity_index) == sphere.assigned_carrier_id
                    });
                    if let Some(carrier) = carrier {
                        sphere.vertical_velocity = 128;
                        sphere.yaw =
                            i16::try_from(heading_for_positions(sphere.position, carrier.position))
                                .expect("carrier attraction heading is 11-bit");
                        let distance = wrapping_xy_distance(sphere.position, carrier.position);
                        if distance <= MANA_CARRIER_ATTRACTION_RADIUS {
                            if distance >= 16 {
                                move_entity(
                                    &mut sphere.position,
                                    sphere.yaw,
                                    0,
                                    MANA_CARRIER_ATTRACTION_SPEED,
                                );
                            } else {
                                sphere.position.x = carrier.position.x;
                                sphere.position.y = carrier.position.y;
                                if sphere.position.z >= carrier.position.z {
                                    if sphere.position.z > carrier.position.z.wrapping_add(512) {
                                        sphere.position.z = sphere
                                            .position
                                            .z
                                            .wrapping_sub(MANA_CARRIER_ATTRACTION_VERTICAL_STEP);
                                    }
                                } else {
                                    sphere.position.z = sphere
                                        .position
                                        .z
                                        .wrapping_add(MANA_CARRIER_ATTRACTION_VERTICAL_STEP);
                                }
                            }
                            let ground = world.ground_height(sphere.position);
                            if sphere.position.z < ground {
                                sphere.position.z = ground;
                            }
                        } else {
                            sphere.assigned_carrier_id = 0;
                        }
                        let sphere_position = sphere.position;
                        self.mana_sphere_map_chains
                            .sync_entity(RenderableMapSeed {
                                entity_index: source_slot,
                                active: true,
                                x: sphere_position.x,
                                y: sphere_position.y,
                            })
                            .expect("qualified attracted sphere source slot fits the map chain");
                        self.finish_temporary_mana_sphere(sphere_index, source_slot);
                        let sphere = &mut self.mana_spheres[sphere_index];
                        sphere.phase = sphere.phase.wrapping_add(1);
                        return;
                    }
                    // Invalid links are cleared, but action 41 does not fall
                    // through to ordinary gravity until its next source turn.
                    sphere.assigned_carrier_id = 0;
                    self.finish_temporary_mana_sphere(sphere_index, source_slot);
                    let sphere = &mut self.mana_spheres[sphere_index];
                    sphere.phase = sphere.phase.wrapping_add(1);
                    return;
                }
            }

            grounded = sphere.advance_free_motion(world);
        }
        let sphere_position = self.mana_spheres[sphere_index].position;
        self.mana_sphere_map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: sphere_position.x,
                y: sphere_position.y,
            })
            .expect("qualified mana sphere source slot fits the map chain");
        if self.mana_spheres[sphere_index].control_flags & MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0 {
            if owner_changed {
                self.mana_spheres[sphere_index]
                    .apply_source_particle_color(player_entity_index, &self.arena.slots);
            }
            self.finish_temporary_mana_sphere(sphere_index, source_slot);
            let sphere = &mut self.mana_spheres[sphere_index];
            sphere.phase = sphere.phase.wrapping_add(1);
            return;
        }
        if !grounded {
            self.mana_spheres[sphere_index]
                .apply_source_particle_color(player_entity_index, &self.arena.slots);
            return;
        }

        let Some(absorbed_slot) = self.first_colliding_mana_sphere_slot(source_slot) else {
            self.mana_spheres[sphere_index]
                .apply_source_particle_color(player_entity_index, &self.arena.slots);
            return;
        };
        let absorbed_index = self
            .mana_spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == absorbed_slot)
            .expect("map chain collision references a live sphere");
        let absorbed = self.mana_spheres[absorbed_index];
        let survivor_index = self
            .mana_spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == source_slot)
            .expect("dispatched sphere remains live");
        let survivor_owner = self.mana_spheres[survivor_index].owner_entity_index;
        self.mana_spheres[survivor_index].mana = self.mana_spheres[survivor_index]
            .mana
            .wrapping_add(absorbed.mana);
        self.mana_spheres[survivor_index].owner_entity_index = merged_mana_owner(
            &self.arena.slots,
            survivor_owner,
            absorbed.owner_entity_index,
        );
        self.mana_spheres[survivor_index].player_entity_index =
            self.mana_spheres[survivor_index].owner_entity_index;

        self.mana_sphere_map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: absorbed_slot,
                active: false,
                x: absorbed.position.x,
                y: absorbed.position.y,
            })
            .expect("qualified mana sphere source slot fits the map chain");
        assert!(
            self.arena.pool.reclaim_slot_immediately(absorbed_slot),
            "absorbed sphere owns its source slot"
        );
        clear_source_record(&mut self.arena.slots[usize::from(absorbed_slot)]);
        self.mana_spheres.remove(absorbed_index);
        self.mana_spheres
            .iter_mut()
            .find(|sphere| sphere.active && sphere.source_entity_index == source_slot)
            .expect("dispatched sphere survives its merge")
            .apply_source_particle_color(player_entity_index, &self.arena.slots);
    }

    /// Finish the source action-41 fade after movement or carrier attraction.
    /// Disable now; the linked slot is reclaimed at the next source boundary.
    fn finish_temporary_mana_sphere(&mut self, sphere_index: usize, source_slot: u16) {
        let sphere = &mut self.mana_spheres[sphere_index];
        let expired = sphere.advance_temporary_lifetime();
        const FADING_FLAGS: u32 = 0x0180_0000;
        let source = &mut self.arena.slots[usize::from(source_slot)];
        source.control_flags = (source.control_flags & !FADING_FLAGS) | (sphere.control_flags & FADING_FLAGS);
        if expired {
            source.control_flags |= SOURCE_DISABLED_FLAG;
            sphere.pending_delete = true;
            self.arena.pool.disable_occupant(SourceOccupant::ManaSphere(sphere.id));
        }
    }

    pub(super) fn first_colliding_mana_sphere_slot(&self, source_slot: u16) -> Option<u16> {
        let sphere = self
            .mana_spheres
            .iter()
            .find(|sphere| sphere.active && sphere.source_entity_index == source_slot)?;
        // The source computes `(position + 128) >> 8`, then narrows the map
        // lookup back to one byte. Do the addition wide so 0xffff rounds
        // through tile 0 exactly as the promoted C expression does.
        let tile_x = ((u32::from(sphere.position.x) + 128) >> 8) as u8;
        let tile_y = ((u32::from(sphere.position.y) + 128) >> 8) as u8;
        for (delta_x, delta_y) in MANA_SPHERE_SEARCH_OFFSETS {
            let search_x = tile_x.wrapping_add_signed(delta_x);
            let search_y = tile_y.wrapping_add_signed(delta_y);
            for candidate_slot in self.mana_sphere_map_chains.entity_chain(search_x, search_y) {
                if candidate_slot == source_slot {
                    continue;
                }
                let candidate = self.mana_spheres.iter().find(|candidate| {
                    candidate.active && candidate.source_entity_index == candidate_slot
                })?;
                if mana_spheres_overlap(*sphere, *candidate) {
                    return Some(candidate_slot);
                }
            }
        }
        None
    }

    pub(super) fn step_death_burst_slot(&mut self, source_slot: u16) {
        let Some(burst) = self
            .death_bursts
            .iter_mut()
            .find(|burst| burst.active && burst.source_entity_index == source_slot)
        else {
            return;
        };
        burst.life_ticks -= 1;
        if burst.life_ticks <= 0 {
            burst.active = false;
            self.arena.pool.disable_slot(source_slot);
            self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
        }
        self.death_bursts.retain(|burst| burst.active);
    }

    pub(super) fn step_mana_carrier_slot<W: FlightWorld>(&mut self, world: &W, source_slot: u16) {
        let Some(original) = self
            .mana_carrier
            .as_ref()
            .copied()
            .filter(|carrier| carrier.active)
        else {
            return;
        };
        if original.source_entity_index != source_slot {
            return;
        }

        let mut position = original.position;
        let mut yaw = original.yaw;
        let mut carried_mana = original.carried_mana;
        let mut owner_entity_index = original.owner_entity_index;
        let mut life = original.life;
        let mut target_sphere_id = original.target_sphere_id;
        let returning_to_castle = original.returning_to_castle;
        let mut valid_target = false;

        if returning_to_castle && self.castle_exists {
            valid_target = true;
            yaw = i16::try_from(heading_for_positions(position, self.castle_position))
                .expect("carrier Castle heading is 11-bit");
            let distance = wrapping_xy_distance(position, self.castle_position);
            let arrival = u32::from(original.speed.cast_unsigned())
                .saturating_mul(u32::from(self.castle_level));
            if distance <= arrival {
                let ground = world.ground_height(position);
                if position.z <= ground.wrapping_add(MANA_CARRIER_GROUND_CLEARANCE)
                    && self.castle_level > 0
                {
                    position.x = self.castle_position.x;
                    position.y = self.castle_position.y;
                    let deposited = carried_mana;
                    self.castle_mana = self.castle_mana.wrapping_add(deposited);
                    carried_mana = 0;
                    owner_entity_index = self.castle_owner_entity_index;
                    life = original.max_life;
                    if deposited != 0 {
                        self.events.push(Level1MissionEvent::CastleManaChanged {
                            mana: self.castle_mana,
                        });
                    }
                }
            } else {
                move_entity(&mut position, yaw, original.pitch, original.speed);
            }
        } else if target_sphere_id != 0 {
            let sphere_index = self.mana_spheres.iter().position(|sphere| {
                sphere.active
                    && sphere.source_entity_index
                        == u16::try_from(target_sphere_id).unwrap_or(u16::MAX)
            });
            if let Some(sphere_index) = sphere_index {
                valid_target = true;
                let sphere = self.mana_spheres[sphere_index];
                yaw = i16::try_from(heading_for_positions(position, sphere.position))
                    .expect("carrier sphere heading is 11-bit");
                if sphere.owner_entity_index == owner_entity_index {
                    let distance = wrapping_xy_distance(position, sphere.position);
                    if distance > MANA_CARRIER_ATTRACTION_RADIUS {
                        self.mana_spheres[sphere_index].assigned_carrier_id = 0;
                    } else {
                        self.mana_spheres[sphere_index].assigned_carrier_id =
                            u32::from(source_slot);
                        if sphere.overlaps_source_axes(
                            position,
                            MANA_CARRIER_COLLISION_HALF_WIDTH,
                            MANA_CARRIER_COLLISION_HALF_WIDTH,
                            MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
                            MANA_CARRIER_COLLISION_HALF_HEIGHT,
                        ) {
                            carried_mana = carried_mana.wrapping_add(sphere.mana);
                            owner_entity_index = sphere.owner_entity_index;
                            life = original.max_life;
                            target_sphere_id = 0;
                            self.mana_spheres[sphere_index].pending_delete = true;
                            if sphere.control_flags & MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0 {
                                self.mana_spheres[sphere_index].control_flags |= SOURCE_DISABLED_FLAG;
                            }
                            self.arena
                                .pool
                                .disable_occupant(SourceOccupant::ManaSphere(sphere.id));
                            self.arena.slots[usize::from(sphere.source_entity_index)]
                                .control_flags |= SOURCE_DISABLED_FLAG;
                            self.events.push(Level1MissionEvent::ManaSphereCollected {
                                sphere_id: sphere.id,
                                carrier_id: u32::from(source_slot),
                                mana: sphere.mana,
                            });
                        }
                    }
                    if distance <= u32::from(original.speed.cast_unsigned()) {
                        position.x = sphere.position.x;
                        position.y = sphere.position.y;
                    } else {
                        move_entity(&mut position, yaw, original.pitch, original.speed);
                    }
                }
            }
        }

        if valid_target {
            relax_to_terrain(
                &mut position,
                world,
                MANA_CARRIER_GROUND_CLEARANCE,
                MANA_CARRIER_DESCENT,
            );
        }

        let carrier = self
            .mana_carrier
            .as_mut()
            .expect("active carrier remains installed during its source action");
        carrier.position = position;
        carrier.yaw = yaw;
        carrier.carried_mana = carried_mana;
        carrier.owner_entity_index = owner_entity_index;
        carrier.life = life;
        carrier.target_sphere_id = target_sphere_id;

        // sub_60EA0 consumes damage after movement, collection, deposit, and
        // outdoor altitude handling.
        if carrier.life >= 0 && carrier.pending_attacker_entity_index != 0 {
            carrier.life = carrier.life.wrapping_sub(carrier.pending_damage);
            if carrier.life < 0 {
                // The source preserves the attacker relation on death.
            } else {
                carrier.pending_attacker_entity_index = 0;
            }
        }
    }
}
