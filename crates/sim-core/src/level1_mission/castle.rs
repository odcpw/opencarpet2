//! Opening mission Castle casting, defense, and construction callbacks.

use crate::campaign::mc2_rules::player::PLAYER_ACTION_ACTIVE;
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, SOURCE_FADING_FLAG};
use crate::combat::collision::{
    source_entities_overlap, squared_wrapping_xy_distance, squared_wrapping_xyz_distance,
};
use crate::{
    FlightState, FlightWorld, Position, SourceAudioCallTag, heading_for_positions, legacy_sqrt,
    mark_source_audio_call, move_entity, pitch_for_delta,
};

use super::events::Level1MissionEvent;
use super::projectiles::Level1Projectile;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::{Level1MissionState, mark_projectile_delivery_source_call, next_rng16};
use crate::combat::projectile::projectile_guidance_angles;
use crate::renderable_map_chain::RenderableMapSeed;
use crate::renderable_map_chain::search::source_map_search_slots;
use crate::source_sprite_tmap::{CastleDefenseShotError, castle_defense_shot_profile};
use crate::spells::castle::source::castle_defense_search_offsets;
use crate::spells::castle::source::{
    CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT, CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH,
    CASTLE_ASSOCIATION_COLLISION_TIMER, CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET,
    CASTLE_CONSTRUCTION_INITIAL_TIMER, CASTLE_CONSTRUCTION_SOUND,
    CASTLE_DEFENSE_INITIAL_SHOT_COUNT, CASTLE_DEFENSE_MAX_LIFE, CASTLE_DEFENSE_ORBIT_RADII,
    CASTLE_DEFENSE_REPEAT_SHOT_COUNT, CASTLE_DESTRUCTION_SOUND, CASTLE_HOLDER_ACTIVATION_TICKS,
    CASTLE_INITIAL_MANA_COST, CASTLE_PROJECTILE_HAND_OFFSET, CASTLE_PROJECTILE_LAUNCH_HEIGHT,
    CASTLE_PROJECTILE_LIFETIME_TICKS, CASTLE_PROJECTILE_SOUND, CASTLE_PROJECTILE_SPEED,
    CASTLE_PROJECTILE_TARGET_DISTANCE, CASTLE_ROOT_ACTION, CASTLE_SPELL_FAMILY,
    CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT, CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
    CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET, CASTLE_STAGE_ONE_LEVEL, CASTLE_STAGE_ONE_LIFE,
    CASTLE_STAGE_ONE_MANA_CAPACITY, CASTLE_STAGE_ONE_PLACEMENT_HALF_Y, CastleBuildFootprint,
    CastleBuildProjectile, CastleCastHand, CastleConstruction, CastleDefenseController,
    CastleDefenseShot, CastleTerrainUpdate,
};
use crate::world::mana::{
    MANA_CARRIER_MAX_LIFE, MANA_CARRIER_MAX_MANA, MANA_CARRIER_SPEED, MANA_SPHERE_MODEL,
    ManaCarrier, ManaSphere,
};
use crate::{
    campaign::source_record::SourceEntityView, level1_mission::actors::is_collected_castle_holder,
};

impl Level1MissionState {
    /// Production constructor for pinned class-10 slot 86.
    ///
    /// Stage-one Level 1 construction invokes the shared constructor after
    /// committing its construction child; the ordinary ascending source
    /// dispatcher subsequently services the controller.
    pub fn spawn_castle_defense_controller(
        &mut self,
        position: Position,
        owner_entity_index: u16,
    ) -> Option<u16> {
        let id = self.next_effect_id;
        let source_entity_index = self.allocate_source_slot(SourceOccupant::CastleDefense(id))?;
        let occupant = SourceOccupant::CastleDefense(id);
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            occupant,
            self.global_rng,
        );
        let record = &mut self.arena.slots[usize::from(source_entity_index)];
        record.phase = source_entity_index as u8;
        record.control_flags &= !8;
        let entity_rng = record.entity_rng;
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        self.castle_defense_controllers
            .push(CastleDefenseController {
                id,
                source_entity_index,
                owner_entity_index,
                position,
                anchor: Position::default(),
                max_life: CASTLE_DEFENSE_MAX_LIFE,
                life: CASTLE_DEFENSE_MAX_LIFE,
                entity_rng,
                target_entity_index: 0,
                yaw: 0,
                pitch: 0,
                action_state: 0,
                timer: 0,
                rise: 0,
                shot_family: 0,
                shot_subspell: 0,
                shots_remaining: CASTLE_DEFENSE_INITIAL_SHOT_COUNT,
                orbit_step: 0,
                variant: 0,
                active: true,
            });
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("castle-defense source slot fits the source map");
        Some(source_entity_index)
    }

    #[must_use]
    pub const fn castle_construction(&self) -> Option<&CastleConstruction> {
        self.castle_construction.as_ref()
    }

    #[must_use]
    pub fn castle_defense_controllers(&self) -> &[CastleDefenseController] {
        &self.castle_defense_controllers
    }

    #[must_use]
    pub fn castle_defense_shots(&self) -> &[CastleDefenseShot] {
        &self.castle_defense_shots
    }

    #[must_use]
    pub fn castle_stage_one_footprint(&self) -> Option<&CastleBuildFootprint> {
        self.castle_stage_one_footprint.as_ref()
    }

    pub fn drain_castle_terrain_updates(
        &mut self,
    ) -> impl Iterator<Item = CastleTerrainUpdate> + '_ {
        self.castle_terrain_updates.drain(..)
    }

    /// Activate the tier-0 Castle holder and create remc2's class-9/model-10
    /// fixed-axis build projectile.
    ///
    /// The caller supplies the combined player/view yaw because the private
    /// renderer-free mission kernel does not own camera state.
    pub fn cast_initial_castle<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        combined_yaw: i16,
    ) -> bool {
        self.cast_initial_castle_inner(world, player, combined_yaw, CastleCastHand::Left, false)
    }

    pub(super) fn cast_accepted_initial_castle<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        combined_yaw: i16,
    ) -> bool {
        let hand = self
            .pending_castle_cast_hand
            .take()
            .unwrap_or(CastleCastHand::Left);
        self.cast_initial_castle_inner(world, player, combined_yaw, hand, true)
    }

    pub(super) fn cast_initial_castle_inner<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        combined_yaw: i16,
        hand: CastleCastHand,
        accepted_this_turn: bool,
    ) -> bool {
        let holder_active = self.castle_holder_active_value();
        if self.player_action != PLAYER_ACTION_ACTIVE
            || !self.has_castle_spell
            || self.player_mana < CASTLE_INITIAL_MANA_COST
            || holder_active > 0
                && !(accepted_this_turn && holder_active == CASTLE_HOLDER_ACTIVATION_TICKS)
        {
            return false;
        }
        let Some(holder_index) = self.actors.iter().position(is_collected_castle_holder) else {
            return false;
        };

        let id = self.next_effect_id;
        let Some(source_entity_index) = self.allocate_source_slot(SourceOccupant::CastleBuild(id))
        else {
            return false;
        };
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            SourceOccupant::CastleBuild(id),
            self.global_rng,
        );
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        self.player_mana -= CASTLE_INITIAL_MANA_COST;
        self.actors[holder_index].state_value = i32::from(CASTLE_HOLDER_ACTIVATION_TICKS);
        let mut position = player.position;
        let side_yaw = match hand {
            CastleCastHand::Left => combined_yaw.wrapping_sub(512),
            CastleCastHand::Right => combined_yaw.wrapping_add(512),
        } & 0x07ff;
        move_entity(&mut position, side_yaw, 0, CASTLE_PROJECTILE_HAND_OFFSET);
        // `sub_68E50` probes the hand offset at the caster's original height.
        // Only after an obstructed side reverts to the caster origin does the
        // Castle projectile receive its +100 launch height.
        if world.ground_height(position) > position.z {
            position = player.position;
        }
        position.z = position.z.wrapping_add(CASTLE_PROJECTILE_LAUNCH_HEIGHT);
        let association_target_entity_index = if self.castle_exists {
            self.castle_source_entity_index
        } else {
            0
        };
        let mut target = if association_target_entity_index == 0 {
            let mut target = player.position;
            move_entity(
                &mut target,
                combined_yaw & 0x07ff,
                0,
                CASTLE_PROJECTILE_TARGET_DISTANCE,
            );
            target.z = world.ground_height(target);
            target
        } else {
            self.castle_position
        };
        if association_target_entity_index != 0 {
            target.z = self.castle_position.z;
        }
        let horizontal = legacy_sqrt(squared_wrapping_xy_distance(position, target));
        let yaw =
            i16::try_from(heading_for_positions(position, target)).expect("11-bit Castle heading");
        let pitch = pitch_for_delta(
            i32::try_from(horizontal).expect("Castle target distance fits i32"),
            i32::from(target.z.wrapping_sub(position.z)),
        );
        self.projectiles
            .push(Level1Projectile::CastleBuild(CastleBuildProjectile {
                id,
                source_entity_index,
                owner_entity_index: player.entity_index,
                position,
                target,
                yaw,
                pitch,
                speed: CASTLE_PROJECTILE_SPEED,
                life_ticks: CASTLE_PROJECTILE_LIFETIME_TICKS,
                association_target_entity_index,
                placement_checked: association_target_entity_index != 0,
                active: true,
            }));
        mark_source_audio_call(SourceAudioCallTag::InitialCastleLaunch);
        self.events
            .push(Level1MissionEvent::CastleProjectileSpawned {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::InitialCastleLaunch,
                projectile_id: id,
                sound_id: CASTLE_PROJECTILE_SOUND,
                source_entity_index,
                position,
                random_state: self.global_rng,
            });
        true
    }

    pub(super) fn step_castle_root_slot<W: FlightWorld>(&mut self, world: &W, source_slot: u16) {
        if !self.castle_exists || self.castle_source_entity_index != source_slot {
            return;
        }
        match self.castle_action {
            CASTLE_ROOT_ACTION => match self.castle_build_state {
                0 if self.castle_level == 0 => {
                    let child_id = self.next_effect_id;
                    let Some(child_slot) = self
                        .arena
                        .allocate_event(
                            SourceOccupant::CastleConstruction(child_id),
                            self.global_rng,
                            &mut self.death_bursts,
                            &mut self.ambient_entities,
                        )
                        .map(|allocation| allocation.slot)
                    else {
                        // `sub_60480` retries on the next root dispatch and
                        // commits no stage, sound, stats, or child state.
                        return;
                    };
                    self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
                    bind_dynamic_source_record(
                        &mut self.arena.slots,
                        child_slot,
                        SourceOccupant::CastleConstruction(child_id),
                        self.global_rng,
                    );
                    self.arena.slots[usize::from(child_slot)].control_flags = 1;
                    // Dynamic entity counters are initialized from the arena
                    // slot's low byte, not from zero.
                    self.arena.slots[usize::from(child_slot)].phase = child_slot as u8;
                    self.castle_construction = Some(CastleConstruction {
                        id: child_id,
                        source_entity_index: child_slot,
                        parent_entity_index: source_slot,
                        owner_entity_index: self.castle_owner_entity_index,
                        position: self.castle_construction_anchor,
                        stage: CASTLE_STAGE_ONE_LEVEL,
                        collision_half_width: CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                        collision_half_depth: CASTLE_STAGE_ONE_PLACEMENT_HALF_Y,
                        max_life: 0,
                        life: 0,
                        control_flags: 1,
                        constructor_latch: 1,
                        yaw: 0,
                        fov: 256,
                        timer: 0,
                        initialized: false,
                        active: true,
                    });
                    mark_source_audio_call(SourceAudioCallTag::CastleConstruction);
                    self.events
                        .push(Level1MissionEvent::CastleConstructionSound {
                            #[cfg(test)]
                            audio_site: crate::MissionAudioSite::CastleConstruction,
                            sound_id: CASTLE_CONSTRUCTION_SOUND,
                            source_entity_index: source_slot,
                            position: self.castle_position,
                        });
                    self.castle_level = CASTLE_STAGE_ONE_LEVEL;
                    let mut defense_position = self.castle_position;
                    defense_position.z = world.ground_height(defense_position).wrapping_add(
                        crate::spells::castle::source::castle_defense_ground_clearance(1),
                    );
                    // `sub_60480` commits the child and stage before
                    // `sub_613D0` tries the single stage-one offset (4,4).
                    // Allocation failure is therefore committed and never
                    // retried from construction completion.
                    let _ = self.spawn_castle_defense_controller(
                        defense_position,
                        self.castle_owner_entity_index,
                    );
                    self.castle_action = CASTLE_ROOT_ACTION;
                    self.castle_build_state = 4;
                    self.castle_life = CASTLE_STAGE_ONE_LIFE;
                    self.castle_max_life = CASTLE_STAGE_ONE_LIFE;
                    self.castle_mana_capacity = CASTLE_STAGE_ONE_MANA_CAPACITY;
                }
                2 => {
                    self.castle_action = 4;
                    self.castle_build_state = 0;
                    self.events.push(Level1MissionEvent::CastleBuilt {
                        level: self.castle_level,
                    });
                }
                4 => {
                    // The construction child mutates the heightfield before
                    // the root's next source dispatch. remc2 re-samples the
                    // root altitude in build state 4 so the visible castle
                    // rises with its terrain rather than remaining embedded.
                    self.castle_position.z = world.ground_height(self.castle_position);
                }
                _ => {}
            },
            4 => {
                // Stable stage-one roots continue to track later terrain
                // mutations before damage, shelter, and mana work.
                self.castle_position.z = world.ground_height(self.castle_position);
                self.consume_castle_damage_mailbox();
                if self.castle_life < 0 {
                    self.castle_action = 6;
                    return;
                }
                let phase = self.arena.slots[usize::from(source_slot)].phase;
                // EndOfCastleProjectile_5F8F0 calls the overflow, carrier, and
                // direct-sphere paths only on even Castle phases.
                if phase & 1 != 0 || self.castle_level != 1 {
                    return;
                }
                let direct_sphere_candidates = self
                    .mana_spheres
                    .iter()
                    .filter(|sphere| sphere.active)
                    .map(|sphere| sphere.source_entity_index)
                    .collect::<Vec<_>>();
                self.eject_castle_mana_overflow(world);
                let carrier_was_dead = self
                    .mana_carrier
                    .as_ref()
                    .is_some_and(|carrier| carrier.active && carrier.life < 0);
                if carrier_was_dead {
                    self.release_mana_carrier_as_sphere(world);
                } else if self
                    .mana_carrier
                    .as_ref()
                    .is_none_or(|carrier| !carrier.active)
                {
                    self.create_stage_one_mana_carrier();
                } else {
                    self.schedule_stage_one_mana_carrier();
                }
                self.absorb_direct_owned_mana_sphere(&direct_sphere_candidates);
            }
            6 => {
                // `sub_5FCA0_destroy_castle_level` requires an ordinary free
                // entity record even though its sentinel-backed terrain
                // removal does not consume that record. With none available,
                // the root returns to action 4 and its still-negative life
                // selects action 6 again on the following dispatch.
                if !self.arena.pool.has_ordinary_free_slot() {
                    self.castle_action = 4;
                    return;
                }
                mark_source_audio_call(SourceAudioCallTag::CastleDestruction);
                self.events.push(Level1MissionEvent::MissionSound {
                    #[cfg(test)]
                    audio_site: crate::MissionAudioSite::CastleDestruction,
                    sound_id: CASTLE_DESTRUCTION_SOUND,
                    source_entity_index: self.castle_source_entity_index,
                    position: self.castle_position,
                    random_state: self.global_rng,
                });
                self.castle_terrain_updates
                    .push(CastleTerrainUpdate::StageDestroyed {
                        position: self.castle_construction_anchor,
                        // `sub_605E0` invokes removal through sentinel
                        // `Entities[0]`; its RNG is distinct from the root.
                        entity_rng: self.arena.slots[0].entity_rng,
                    });
                self.release_mana_carrier_as_sphere(world);
                self.castle_level = 0;
                self.castle_action = 4;
                self.castle_build_state = 0;
                self.castle_mana = 0;
                self.castle_mana_capacity = 5_000;
                self.castle_owner_entity_index = 0;
                self.castle_association_owner_entity_index = 0;
                self.castle_association_timer = 0;
                self.castle_exists = false;
                self.arena
                    .pool
                    .disable_occupant(SourceOccupant::CastleRoot(self.castle_presentation_id));
                self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
            }
            _ => {}
        }
    }

    pub(super) fn create_stage_one_mana_carrier(&mut self) {
        let Some(carrier_slot) = self.allocate_mana_carrier_source() else {
            return;
        };
        self.arena.slots[usize::from(carrier_slot)].phase = carrier_slot as u8;
        let entity_rng = self.arena.slots[usize::from(carrier_slot)].entity_rng;
        self.mana_carrier = Some(ManaCarrier {
            id: u32::from(carrier_slot),
            source_entity_index: carrier_slot,
            entity_rng,
            owner_entity_index: self.castle_owner_entity_index,
            position: self.castle_position,
            yaw: 0,
            pitch: 0,
            speed: MANA_CARRIER_SPEED,
            life: MANA_CARRIER_MAX_LIFE,
            max_life: MANA_CARRIER_MAX_LIFE,
            max_mana: MANA_CARRIER_MAX_MANA,
            target_sphere_id: 0,
            carried_mana: 0,
            returning_to_castle: false,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            active: true,
        });
    }

    pub(super) fn schedule_stage_one_mana_carrier(&mut self) {
        if !self.targeting_imported_lists_sampled {
            self.rebuild_targeting_source_lists();
        }
        let Some(carrier) = self
            .mana_carrier
            .as_ref()
            .copied()
            .filter(|carrier| carrier.active)
        else {
            return;
        };
        let must_return = self.secured_mana_component.saturating_add(self.castle_mana)
            >= self.castle_mana_capacity
            || carrier.carried_mana >= carrier.max_mana;
        let mut target = None;
        let mut target_distance = u32::MAX;
        if !must_return {
            for source_entity_index in self.arena.targeting.class_10_auxiliary() {
                let Some(sphere) = self.mana_spheres.iter().find(|sphere| {
                    sphere.source_entity_index == source_entity_index
                        && sphere.active
                        && self.arena.slots[usize::from(sphere.source_entity_index)].model
                            == MANA_SPHERE_MODEL
                        && sphere.owner_entity_index == carrier.owner_entity_index
                        && (sphere.assigned_carrier_id == 0
                            || sphere.assigned_carrier_id == carrier.id)
                        && (self.arena.slots[usize::from(sphere.source_entity_index)].control_flags
                            & (SOURCE_DISABLED_FLAG | SOURCE_FADING_FLAG))
                            == 0
                }) else {
                    continue;
                };
                let distance = squared_wrapping_xyz_distance(carrier.position, sphere.position);
                if distance < target_distance {
                    target = Some(sphere.source_entity_index);
                    target_distance = distance;
                }
            }
        }
        let carrier = self
            .mana_carrier
            .as_mut()
            .expect("copied active carrier remains installed");
        if let Some(target_slot) = target {
            carrier.target_sphere_id = u32::from(target_slot);
            carrier.returning_to_castle = false;
        } else {
            carrier.target_sphere_id = u32::from(self.castle_source_entity_index);
            carrier.returning_to_castle = true;
        }
    }

    pub(super) fn eject_castle_mana_overflow<W: FlightWorld>(&mut self, world: &W) {
        let mut overflow = if self.secured_mana_component.saturating_add(self.castle_mana)
            > self.castle_mana_capacity
        {
            self.castle_mana.wrapping_sub(self.castle_mana_capacity)
        } else {
            0
        };
        if self.castle_level == 0 {
            overflow = self.castle_mana;
        }
        if overflow <= 0 {
            return;
        }

        if !self.arena.pool.has_ordinary_free_slot() {
            self.arena.pool.rebuild_free_stack();
        }
        let available = i32::try_from(self.arena.pool.free_stack.len())
            .expect("bounded source-pool free count fits i32");
        if available <= 0 {
            return;
        }
        let requested = (overflow / 1_000).clamp(1, 32);
        let count = available.min(requested);
        let mut share = overflow / count;
        for _ in 0..count {
            if share <= 0 {
                break;
            }
            if self.spawn_castle_overflow_sphere(world, share).is_some() {
                overflow = overflow.wrapping_sub(share);
                self.castle_mana = self.castle_mana.wrapping_sub(share);
                if overflow < share {
                    share = overflow;
                }
            }
        }
    }

    pub(super) fn spawn_castle_overflow_sphere<W: FlightWorld>(
        &mut self,
        world: &W,
        mana: i32,
    ) -> Option<u32> {
        let sphere_slot = self.allocate_mana_sphere_source()?;
        let id = u32::from(sphere_slot);
        let phase = sphere_slot as u8;
        self.arena.slots[usize::from(sphere_slot)].phase = phase;
        let sphere_rng = next_rng16(self.arena.slots[usize::from(sphere_slot)].entity_rng);
        self.arena.slots[usize::from(sphere_slot)].entity_rng = sphere_rng;
        let source_act_speed =
            i16::try_from(sphere_rng % 0x30 + 16).expect("Castle overflow sphere speed fits i16");
        let height_above_ground = i32::from(self.castle_position.z)
            - i32::from(world.ground_height(self.castle_position));
        let vertical_velocity = (1_024 - height_above_ground).wrapping_div(8) as i16;

        let castle_record = &mut self.arena.slots[usize::from(self.castle_source_entity_index)];
        castle_record.entity_rng = next_rng16(castle_record.entity_rng);
        let radius = i16::try_from(castle_record.entity_rng % 0x1400 + 3_840)
            .expect("Castle overflow radius fits i16");
        castle_record.entity_rng = next_rng16(castle_record.entity_rng);
        let yaw = i16::try_from(castle_record.entity_rng & 0x07ff)
            .expect("Castle overflow yaw is 11-bit");
        let mut position = self.castle_position;
        move_entity(&mut position, yaw, 0, radius);

        self.mana_spheres.push(ManaSphere {
            id,
            source_entity_index: sphere_slot,
            action: 41,
            entity_rng: sphere_rng,
            position,
            velocity_x: 0,
            velocity_y: 0,
            vertical_velocity,
            yaw: 0,
            roll: 0,
            actual_speed: source_act_speed,
            max_life: 300,
            life: 300,
            mana,
            owner_entity_index: self.castle_owner_entity_index,
            particle_index: 53,
            collision_yaw: 28,
            collision_pitch: 28,
            collision_roll: 28,
            collision_fov: 28,
            player_entity_index: self.castle_owner_entity_index,
            incoming_owner_entity_index: 0,
            incoming_possession_payload: 0,
            ordinary_damage_payload: 0,
            ordinary_damage_owner: 0,
            attraction_source_entity_index: 0,
            attraction_step: 0,
            attraction_distance_high: 0,
            assigned_carrier_id: 0,
            assigned_defender_slot: 0,
            control_flags: 8,
            phase,
            active: true,
            pending_delete: false,
        });
        self.mana_sphere_map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: sphere_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("qualified Castle overflow sphere fits the map chain");
        self.events.push(Level1MissionEvent::ManaSphereSpawned {
            sphere_id: id,
            source_entity_index: self.castle_source_entity_index,
            mana,
        });
        Some(id)
    }

    pub(super) fn absorb_direct_owned_mana_sphere(&mut self, candidates: &[u16]) {
        if self.castle_mana >= self.castle_mana_capacity {
            return;
        }
        let absorbed_index = self
            .mana_spheres
            .iter()
            .enumerate()
            .filter(|(_, sphere)| {
                sphere.active
                    && sphere.owner_entity_index == self.castle_owner_entity_index
                    && candidates.contains(&sphere.source_entity_index)
                    && {
                        let dx = i32::from(
                            sphere
                                .position
                                .x
                                .wrapping_sub(self.castle_position.x)
                                .cast_signed(),
                        )
                        .abs();
                        let dy = i32::from(
                            sphere
                                .position
                                .y
                                .wrapping_sub(self.castle_position.y)
                                .cast_signed(),
                        )
                        .abs();
                        dx < i32::from(CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH)
                            + i32::from(sphere.collision_pitch)
                            && dy
                                < i32::from(CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH)
                                    + i32::from(sphere.collision_roll)
                    }
            })
            .min_by_key(|(_, sphere)| sphere.source_entity_index)
            .map(|(index, _)| index);
        let Some(absorbed_index) = absorbed_index else {
            return;
        };
        let sphere = self.mana_spheres[absorbed_index];
        self.castle_mana = self.castle_mana.wrapping_add(sphere.mana);
        self.mana_spheres[absorbed_index].pending_delete = true;
        if sphere.control_flags & crate::world::mana::MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0 {
            self.mana_spheres[absorbed_index].control_flags |= SOURCE_DISABLED_FLAG;
        }
        self.arena
            .pool
            .disable_occupant(SourceOccupant::ManaSphere(sphere.id));
        self.arena.slots[usize::from(sphere.source_entity_index)].control_flags |=
            SOURCE_DISABLED_FLAG;
        self.events.push(Level1MissionEvent::CastleManaChanged {
            mana: self.castle_mana,
        });
    }

    pub(super) fn release_mana_carrier_as_sphere<W: FlightWorld>(&mut self, world: &W) {
        let Some(carrier) = self
            .mana_carrier
            .as_ref()
            .copied()
            .filter(|carrier| carrier.active)
        else {
            return;
        };
        if carrier.carried_mana > 0 {
            let rng_after_conversion = next_rng16(carrier.entity_rng);
            if let Some(installed) = self.mana_carrier.as_mut() {
                installed.entity_rng = rng_after_conversion;
            }
            self.spawn_mana_sphere_from_death(
                world,
                carrier.source_entity_index,
                carrier.position,
                carrier.yaw,
                rng_after_conversion,
                carrier.carried_mana,
                carrier.owner_entity_index,
            );
        }
        if let Some(installed) = self.mana_carrier.as_mut() {
            if carrier.carried_mana > 0 {
                installed.owner_entity_index = 0;
            }
            installed.active = false;
        }
        self.arena
            .pool
            .disable_occupant(SourceOccupant::ManaCarrier(u32::from(
                carrier.source_entity_index,
            )));
        self.arena.slots[usize::from(carrier.source_entity_index)].control_flags |=
            SOURCE_DISABLED_FLAG;
    }

    pub(super) fn step_castle_construction_slot(&mut self, player: &FlightState, source_slot: u16) {
        let restoration = self
            .castle_construction
            .as_ref()
            .is_none_or(|child| child.source_entity_index != source_slot);
        let (child_id, child_position, child_stage) = {
            let child = self
                .castle_construction
                .as_mut()
                .filter(|child| child.active && child.source_entity_index == source_slot)
                .or_else(|| {
                    self.house_completion_constructions
                        .iter_mut()
                        .find(|child| child.active && child.source_entity_index == source_slot)
                });
            let Some(child) = child else {
                return;
            };
            if !child.initialized {
                child.initialized = true;
                child.timer = CASTLE_CONSTRUCTION_INITIAL_TIMER;
            }
            if child.timer > 0 {
                child.timer -= 1;
                if child.timer == 0 {
                    // Restoration constructors retain byte_0x3B; ordinary
                    // castle construction clears it in `sub_60480`.
                    child.timer = if restoration && child.constructor_latch != 0 {
                        -25
                    } else {
                        -1
                    };
                } else if child.stage != 0 {
                    // BUILD 0 has zero width/height. Applying the stage-one
                    // footprint here would build a phantom castle at (0, 0).
                    self.castle_terrain_updates
                        .push(CastleTerrainUpdate::ConstructionPass {
                            position: child.position,
                            remaining: child.timer,
                        });
                }
                return;
            }
            child.timer += 1;
            if child.timer != 0 {
                return;
            }
            child.active = false;
            (child.id, child.position, child.stage)
        };
        self.castle_build_state = 2;
        if child_stage != 0 {
            self.castle_terrain_updates
                .push(CastleTerrainUpdate::ConstructionCompleted {
                    position: child_position,
                });
        }
        self.arena
            .pool
            .disable_occupant(SourceOccupant::CastleConstruction(child_id));
        self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
        if let Some(source_family) = self.award_spell_experience(CASTLE_SPELL_FAMILY, 1) {
            self.emit_ability_improved(source_family, player.position);
        }
    }

    pub(super) fn castle_defense_candidate_eligible(
        &self,
        candidate: SourceEntityView,
        owner_entity_index: u16,
    ) -> bool {
        if !candidate.active || candidate.source_id == owner_entity_index {
            return false;
        }
        if candidate.class == 3 {
            return matches!(candidate.model, 0 | 1 | 3);
        }
        if candidate.class != 5 || candidate.model == 22 {
            return false;
        }
        !self.actors.iter().any(|actor| {
            actor.source_entity_index == candidate.source_entity_index
                && actor.stage_var_2 == 14
                && actor.owner_id.cast_unsigned() == owner_entity_index
        })
    }

    pub(super) fn first_castle_defense_target(
        &self,
        position: Position,
        owner_entity_index: u16,
    ) -> Option<SourceEntityView> {
        let offsets = castle_defense_search_offsets();
        for entity_index in source_map_search_slots(&self.arena.map_chains, position, &offsets) {
            let Some(candidate) = self.resolved_targeting_source_view(entity_index) else {
                continue;
            };
            if self.castle_defense_candidate_eligible(candidate, owner_entity_index) {
                return Some(candidate);
            }
        }
        None
    }

    pub(super) fn disable_castle_defense_controller(
        &mut self,
        source_slot: u16,
        position: Position,
    ) {
        if let Some(controller) = self
            .castle_defense_controllers
            .iter_mut()
            .find(|controller| controller.source_entity_index == source_slot)
        {
            controller.active = false;
        }
        self.arena.pool.disable_slot(source_slot);
        self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: false,
                x: position.x,
                y: position.y,
            })
            .expect("castle-defense source slot fits the source map");
    }

    pub(super) fn step_castle_defense_slot<W: FlightWorld>(&mut self, world: &W, source_slot: u16) {
        let Some(index) = self
            .castle_defense_controllers
            .iter()
            .position(|controller| {
                controller.source_entity_index == source_slot && controller.active
            })
        else {
            return;
        };
        let mut controller = self.castle_defense_controllers[index];
        if controller.life < 0 || controller.owner_entity_index == 0 {
            self.disable_castle_defense_controller(source_slot, controller.position);
            return;
        }

        match controller.action_state {
            0 => {
                controller.anchor = controller.position;
                controller.action_state = 1;
            }
            1 => {
                controller.entity_rng = next_rng16(controller.entity_rng);
                controller.timer = i32::from(controller.entity_rng % 48) + 16;
                controller.action_state = 2;
                controller.timer -= 1;
                if controller.timer == 0 {
                    controller.action_state = 3;
                }
            }
            2 => {
                controller.timer -= 1;
                if controller.timer == 0 {
                    controller.action_state = 3;
                }
            }
            3 => {
                if self.arena.slots[usize::from(source_slot)].phase & 0x3f == 0
                    && let Some(target) = self.first_castle_defense_target(
                        controller.position,
                        controller.owner_entity_index,
                    )
                {
                    controller.target_entity_index = target.source_entity_index;
                    controller.action_state = 4;
                }
            }
            4 | 5 => {
                if controller.action_state == 4 {
                    controller.action_state = 5;
                    controller.timer = 4;
                }
                controller.timer -= 1;
                if controller.timer == 0 {
                    controller.action_state = 6;
                    controller.rise = 0;
                } else {
                    controller.rise = controller.rise.wrapping_add(160);
                }
            }
            6 => {
                controller.anchor.z = controller.position.z;
                controller.entity_rng = next_rng16(controller.entity_rng);
                let selection = controller.entity_rng % 100;
                let spell = if selection == 0 {
                    4
                } else if selection <= 5 {
                    u8::from(controller.variant == 1) + 2
                } else {
                    u8::from(controller.variant != 1)
                };
                let (family, subspell, shots) = match spell {
                    0 => (0, 1, CASTLE_DEFENSE_REPEAT_SHOT_COUNT),
                    1 => (7, 0, CASTLE_DEFENSE_REPEAT_SHOT_COUNT),
                    2 => (7, 1, CASTLE_DEFENSE_INITIAL_SHOT_COUNT),
                    3 => (0, 2, CASTLE_DEFENSE_INITIAL_SHOT_COUNT),
                    4 => (9, 0, CASTLE_DEFENSE_INITIAL_SHOT_COUNT),
                    _ => unreachable!("castle-defense spell selector is bounded"),
                };
                controller.shot_family = family;
                controller.shot_subspell = subspell;
                controller.shots_remaining = shots;
                controller.action_state = 7;
                if self.fire_castle_defense_shot(&mut controller).is_err() {
                    return;
                }
            }
            7 | 8 => {
                if self.fire_castle_defense_shot(&mut controller).is_err() {
                    return;
                }
            }
            9 => {
                self.disable_castle_defense_controller(source_slot, controller.position);
                return;
            }
            10 => {
                self.spawn_death_burst_from_death(source_slot, controller.position);
                self.disable_castle_defense_controller(source_slot, controller.position);
                return;
            }
            _ => {}
        }

        if controller.orbit_step != 0 {
            let ordinal = usize::from(controller.orbit_step.unsigned_abs());
            let radius = CASTLE_DEFENSE_ORBIT_RADII
                .get(ordinal)
                .copied()
                .unwrap_or(0);
            let mut position = controller.anchor;
            move_entity(
                &mut position,
                controller.yaw,
                controller.pitch,
                radius.wrapping_neg(),
            );
            controller.position = position;
            controller.orbit_step = controller.orbit_step.wrapping_add(1);
            if controller.orbit_step > 6 {
                controller.orbit_step = -5;
            }
        }

        let clearance = crate::spells::castle::source::castle_defense_ground_clearance(
            u16::from(self.castle_level),
        );
        let ground = world.ground_height(controller.position);
        let floor = ground.wrapping_add(clearance);
        if controller.position.z < floor {
            controller.position.z = floor;
        } else if controller.rise != 0 {
            controller.position.z = floor.wrapping_add(controller.rise);
        } else if controller.orbit_step == 0 {
            let delta = i32::from(controller.position.z) - i32::from(floor);
            if delta.abs() > 32 {
                controller.position.z =
                    controller
                        .position
                        .z
                        .wrapping_add(if delta <= 0 { 16 } else { -16 });
            }
            controller.position.z = controller.position.z.wrapping_add(
                if self.arena.slots[usize::from(source_slot)].phase & 8 != 0 {
                    6
                } else {
                    -6
                },
            );
        }
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: controller.position.x,
                y: controller.position.y,
            })
            .expect("castle-defense source slot fits the source map");
        self.castle_defense_controllers[index] = controller;
    }

    pub(super) fn fire_castle_defense_shot(
        &mut self,
        controller: &mut CastleDefenseController,
    ) -> Result<(), CastleDefenseShotError> {
        let profile =
            castle_defense_shot_profile(controller.shot_family, controller.shot_subspell)?;
        let Some(target) = self
            .resolved_targeting_source_view(controller.target_entity_index)
            .filter(|target| {
                target.active
                    && target.life >= 0
                    && target.control_flags & SOURCE_DISABLED_FLAG == 0
            })
        else {
            controller.target_entity_index = 0;
            controller.action_state = 1;
            return Ok(());
        };
        let first_shot = controller.action_state == 7;
        let id = self.next_effect_id;
        let Some(source_entity_index) =
            self.allocate_source_slot(SourceOccupant::CastleDefenseShot(id))
        else {
            controller.action_state = 8;
            return Ok(());
        };
        let record = &mut self.arena.slots[usize::from(source_entity_index)];
        record.active = true;
        record.class = profile.entity_class;
        record.model = profile.entity_model;
        record.action = profile.entity_action;
        record.phase = source_entity_index as u8;
        record.entity_rng = source_entity_index.wrapping_add(self.global_rng as u16);
        record.control_flags = 8;
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        let (yaw, pitch) = projectile_guidance_angles(controller.position, target.position);
        controller.yaw = yaw & 0x07ff;
        controller.pitch = pitch & 0x07ff;
        controller.orbit_step = if controller.orbit_step == 0 {
            1
        } else {
            controller.orbit_step.saturating_add(1).min(5)
        };
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: controller.position.x,
                y: controller.position.y,
            })
            .expect("castle-defense shot source slot fits the source map");
        self.castle_defense_shots.push(CastleDefenseShot {
            id,
            source_entity_index,
            owner_entity_index: controller.owner_entity_index,
            target_entity_index: target.source_entity_index,
            position: controller.position,
            yaw,
            pitch,
            spell_family: controller.shot_family,
            subspell: controller.shot_subspell,
            entity_class: profile.entity_class,
            entity_model: profile.entity_model,
            entity_action: profile.entity_action,
            xclass: profile.xclass,
            xmodel: profile.xmodel,
            source_life_ticks: profile.source_life_ticks,
            source_variant_byte: profile.source_variant_byte,
            source_subspell_index: profile.source_subspell_index,
            entity_parameter_index: profile.entity_parameter_index,
            particle_parameter_index: profile.particle_parameter_index,
            base_tmap: profile.base_tmap,
            render_mode: profile.render_mode,
            logical_height: profile.logical_height,
            speed: profile.movement_speed,
            first_shot,
            active: true,
        });
        if first_shot {
            mark_projectile_delivery_source_call();
            self.events.push(Level1MissionEvent::MissionSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                sound_id: profile.sound_id,
                source_entity_index: self.castle_source_entity_index,
                position: self.castle_position,
                random_state: self.global_rng,
            });
        }
        self.events.push(Level1MissionEvent::CastleDefenseShot {
            controller_entity_index: controller.source_entity_index,
            target_entity_index: target.source_entity_index,
            projectile_entity_index: source_entity_index,
            spell_family: controller.shot_family,
            subspell: controller.shot_subspell,
            yaw,
            pitch,
            first_shot,
        });
        controller.shots_remaining = controller.shots_remaining.saturating_sub(1);
        if controller.shots_remaining == 0 {
            controller.target_entity_index = 0;
            controller.action_state = 1;
        } else {
            controller.action_state = 8;
        }
        Ok(())
    }

    pub(super) fn step_castle_association_slot(&mut self, source_slot: u16) {
        let (association_id, linked_owner, reset_holder) = {
            let Some(association) = self.castle_associations.iter_mut().find(|association| {
                association.active && association.source_entity_index == source_slot
            }) else {
                return;
            };
            let original_life = association.life;
            association.update_count = association.update_count.wrapping_add(1);
            association.life = original_life.wrapping_sub(1);
            let mut linked_owner = None;
            let mut reset_holder = false;
            if original_life >= 0 && !association.collision_attempted {
                association.collision_attempted = true;
                let collided = self.castle_exists
                    && self.castle_source_entity_index != 0
                    && association.owner_entity_index == self.castle_owner_entity_index
                    && source_entities_overlap(
                        association.position,
                        CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH,
                        CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET,
                        CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT,
                        self.castle_position,
                        CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                        CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
                        CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT,
                    );
                if collided {
                    linked_owner = Some(association.owner_entity_index);
                } else {
                    reset_holder = true;
                }
            }
            // `sub_389F0` always disables 10/43/45 after its single
            // collision-association attempt.
            association.active = false;
            (association.id, linked_owner, reset_holder)
        };
        if let Some(owner_entity_index) = linked_owner {
            self.castle_association_owner_entity_index = owner_entity_index;
            self.castle_association_timer = CASTLE_ASSOCIATION_COLLISION_TIMER;
        }
        if reset_holder {
            self.set_castle_holder_active_value(0);
        }
        self.arena
            .pool
            .disable_occupant(SourceOccupant::CastleAssociation(association_id));
        self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
    }
}
