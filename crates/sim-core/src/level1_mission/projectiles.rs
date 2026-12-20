//! Opening mission projectile construction, guidance, and contact dispatch.

use crate::campaign::mc2_rules::archer::ArcherArrowProjectile;
use crate::campaign::mc2_rules::effects::{DeathBurst, WATER_SPLASH_MODEL};
use crate::campaign::mc2_rules::firefly::{
    FIREFLY_FIREBALL_PITCH_TURN_LIMIT, FireflyFireballProjectile,
};
use crate::campaign::mc2_rules::player::{
    PLAYER_ACTION_ACTIVE, PLAYER_COLLISION_HALF_HEIGHT, PLAYER_COLLISION_HALF_WIDTH,
    PLAYER_COLLISION_VERTICAL_OFFSET,
};
use crate::campaign::source_record::SOURCE_DISABLED_FLAG;
use crate::combat::collision::{source_entities_overlap, squared_wrapping_xy_distance};
use crate::spells::castle::source::approach_i16_by;
use crate::{
    FlightState, FlightWorld, Position, SourceAudioCallTag, heading_for_positions, legacy_sqrt,
    mark_source_audio_call, move_entity, pitch_for_delta, turn_toward,
};

use super::actors::{Level1ActorKind, Level1PossessedBuilding, Level1SpeedTrail};
use super::events::Level1MissionEvent;
use super::source_pool::{SourceOccupant, bind_castle_association, bind_dynamic_source_record};
use crate::campaign::source_rng::GlobalRngSite;
use super::{Level1MissionState, mark_projectile_delivery_source_call, next_rng16};
use crate::combat::projectile::{
    PROJECTILE_ACQUISITION_ANGLE, ProjectileCollisionCandidate, ProjectileCollisionKind,
    ProjectileGuidanceTarget, best_projectile_guidance_target, collision_target_top,
    first_archer_arrow_source_map_hit, first_fireball_source_map_hit,
    first_possession_source_map_hit, projectile_guidance_angles,
};
use crate::renderable_map_chain::RenderableMapSeed;
use crate::spells::castle::source::{
    CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT, CASTLE_PROJECTILE_COLLISION_HALF_WIDTH,
    CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET, CASTLE_PROJECTILE_SPEED,
    CASTLE_PROJECTILE_TURN_LIMIT, CASTLE_ROOT_ACTION, CASTLE_ROOT_CONSTRUCTOR_LIFE,
    CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT, CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
    CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET, CastleAssociationEffect, CastleBuildProjectile,
    castle_placement_rejection, castle_placement_valid, castle_root_positions,
};
use crate::spells::fireball::{
    FIREBALL_HOMING_PITCH_TURN_LIMIT, FIREBALL_HOMING_YAW_TURN_LIMIT, FIREBALL_IMPACT_MODEL,
    FIREBALL_INITIAL_YAW_TURN_LIMIT, FIREBALL_LAUNCH_MAX_SPEED, FIREBALL_LAUNCH_MIN_SPEED,
    FIREBALL_LAUNCH_SOUND, FIREBALL_LIFETIME_TICKS,
    FIREBALL_PAYLOAD, FIREBALL_SPEED, FIREBALL_SPELL_FAMILY, FireballImpact, FireballProjectile,
};
use crate::spells::possession::{
    POSSESSION_ATTRACTION_LIFE, POSSESSION_ATTRACTION_MODEL, POSSESSION_IMPACT_LIFE,
    POSSESSION_IMPACT_MODEL, POSSESSION_LAUNCH_SOUND, POSSESSION_MANA_COST,
    POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT, POSSESSION_PROJECTILE_LIFETIME_TICKS,
    POSSESSION_PROJECTILE_SPEED, POSSESSION_SPELL_FAMILY, POSSESSION_STRONG_IMPACT_MODEL,
    POSSESSION_STRONG_IMPACT_PAYLOAD, PossessionProjectile, possession_spell_profile,
};
use crate::world::mana::{
    MANA_CARRIER_COLLISION_HALF_HEIGHT, MANA_CARRIER_COLLISION_HALF_WIDTH,
    MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level1Projectile {
    PlayerFireball(FireballProjectile),
    ArcherArrow(ArcherArrowProjectile),
    FireflyFireball(FireflyFireballProjectile),
    CastleBuild(CastleBuildProjectile),
    Possession(PossessionProjectile),
}

impl Level1Projectile {
    #[must_use]
    pub const fn id(self) -> u32 {
        match self {
            Self::PlayerFireball(projectile) => projectile.id,
            Self::ArcherArrow(projectile) => projectile.id,
            Self::FireflyFireball(projectile) => projectile.id,
            Self::CastleBuild(projectile) => projectile.id,
            Self::Possession(projectile) => projectile.id,
        }
    }

    #[must_use]
    pub const fn active(self) -> bool {
        match self {
            Self::PlayerFireball(projectile) => projectile.active,
            Self::ArcherArrow(projectile) => projectile.active,
            Self::FireflyFireball(projectile) => projectile.active,
            Self::CastleBuild(projectile) => projectile.active,
            Self::Possession(projectile) => projectile.active,
        }
    }

    #[must_use]
    pub const fn source_entity_index(self) -> u16 {
        match self {
            Self::PlayerFireball(projectile) => projectile.source_entity_index,
            Self::ArcherArrow(projectile) => projectile.source_entity_index,
            Self::FireflyFireball(projectile) => projectile.source_entity_index,
            Self::CastleBuild(projectile) => projectile.source_entity_index,
            Self::Possession(projectile) => projectile.source_entity_index,
        }
    }

    #[must_use]
    pub const fn position(self) -> Position {
        match self {
            Self::PlayerFireball(projectile) => projectile.position,
            Self::ArcherArrow(projectile) => projectile.position,
            Self::FireflyFireball(projectile) => projectile.position,
            Self::CastleBuild(projectile) => projectile.position,
            Self::Possession(projectile) => projectile.position,
        }
    }

    pub(super) const fn source_occupant(self) -> SourceOccupant {
        match self {
            Self::PlayerFireball(projectile) => SourceOccupant::PlayerFireball(projectile.id),
            Self::ArcherArrow(projectile) => SourceOccupant::ArcherArrow(projectile.id),
            Self::FireflyFireball(projectile) => SourceOccupant::FireflyFireball(projectile.id),
            Self::CastleBuild(projectile) => SourceOccupant::CastleBuild(projectile.id),
            Self::Possession(projectile) => SourceOccupant::Possession(projectile.id),
        }
    }
}

impl Level1MissionState {
    #[must_use]
    pub fn projectiles(&self) -> &[Level1Projectile] {
        &self.projectiles
    }

    #[must_use]
    pub fn castle_associations(&self) -> &[CastleAssociationEffect] {
        &self.castle_associations
    }

    #[must_use]
    pub fn impacts(&self) -> &[FireballImpact] {
        &self.impacts
    }

    #[must_use]
    pub fn possessed_buildings(&self) -> &[Level1PossessedBuilding] {
        &self.possessed_buildings
    }

    #[must_use]
    pub fn speed_trails(&self) -> &[Level1SpeedTrail] {
        &self.speed_trails
    }

    #[must_use]
    pub fn death_bursts(&self) -> &[DeathBurst] {
        &self.death_bursts
    }

    pub fn spawn_fireball(&mut self, player: &FlightState) -> bool {
        self.spawn_fireball_with_look(player, 0, 0)
    }

    pub fn spawn_fireball_with_look(
        &mut self,
        player: &FlightState,
        camera_look_yaw: i16,
        camera_look_pitch: i16,
    ) -> bool {
        if self.player_action != PLAYER_ACTION_ACTIVE
            || !self.has_fireball
            || self.player_mana < self.fireball_mana_cost
        {
            return false;
        }
        let Some((id, source_entity_index)) =
            self.allocate_effect_source(SourceOccupant::PlayerFireball)
        else {
            return false;
        };
        self.player_mana -= self.fireball_mana_cost;
        let mut position = player.position;
        position.z = position.z.wrapping_add(100);
        self.projectiles
            .push(Level1Projectile::PlayerFireball(FireballProjectile {
                id,
                source_entity_index,
                owner_entity_index: player.entity_index,
                position,
                yaw: player.yaw.wrapping_add(camera_look_yaw) & 0x07ff,
                pitch: player.effective_pitch.wrapping_add(camera_look_pitch) & 0x07ff,
                speed: FIREBALL_SPEED
                    .wrapping_add(player.actual_speed)
                    .clamp(FIREBALL_LAUNCH_MIN_SPEED, FIREBALL_LAUNCH_MAX_SPEED),
                life_ticks: FIREBALL_LIFETIME_TICKS,
                payload: FIREBALL_PAYLOAD,
                target_entity_index: 0,
                acquisition_initialized: false,
                active: true,
            }));
        self.events
            .push(Level1MissionEvent::FireballSpawned { projectile_id: id });
        mark_projectile_delivery_source_call();
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::FireballLaunch,
            sound_id: FIREBALL_LAUNCH_SOUND,
            source_entity_index,
            position,
            random_state: self.global_rng,
        });
        true
    }

    pub fn spawn_possession(&mut self, player: &FlightState) -> bool {
        self.spawn_possession_with_look(player, 0, 0)
    }

    pub fn spawn_possession_with_look(
        &mut self,
        player: &FlightState,
        camera_look_yaw: i16,
        camera_look_pitch: i16,
    ) -> bool {
        if self.player_action != PLAYER_ACTION_ACTIVE
            || !self.has_possession
            || self.player_mana < POSSESSION_MANA_COST
        {
            return false;
        }
        let profile = possession_spell_profile(self.possession_tier);
        let Some((id, source_entity_index)) =
            self.allocate_effect_source(SourceOccupant::Possession)
        else {
            return false;
        };
        let source = &mut self.arena.slots[usize::from(source_entity_index)];
        source.model = profile.projectile_model;
        source.action = profile.projectile_action;
        self.player_mana -= POSSESSION_MANA_COST;
        let mut position = player.position;
        position.z = position.z.wrapping_add(100);
        self.projectiles
            .push(Level1Projectile::Possession(PossessionProjectile {
                id,
                source_entity_index,
                owner_entity_index: player.entity_index,
                position,
                yaw: player.yaw.wrapping_add(camera_look_yaw) & 0x07ff,
                pitch: player.effective_pitch.wrapping_add(camera_look_pitch) & 0x07ff,
                // Possession's dedicated caster adds the carpet's speed after
                // construction without Fireball's 384..8192 clamp.
                speed: POSSESSION_PROJECTILE_SPEED.wrapping_add(player.actual_speed),
                life_ticks: POSSESSION_PROJECTILE_LIFETIME_TICKS,
                tier: profile.tier,
                output_subtype: profile.output_subtype,
                attraction_radius_squared: profile.attraction_radius_squared,
                target_entity_index: 0,
                acquisition_initialized: false,
                active: true,
            }));
        self.events
            .push(Level1MissionEvent::PossessionSpawned { projectile_id: id });
        mark_source_audio_call(if profile.tier == 0 {
            SourceAudioCallTag::PossessionLaunchBasic
        } else {
            SourceAudioCallTag::PossessionLaunchTiered
        });
        self.events.push(Level1MissionEvent::MissionSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::PossessionLaunch,
            sound_id: POSSESSION_LAUNCH_SOUND,
            source_entity_index,
            position,
            random_state: self.global_rng,
        });
        true
    }

    pub(super) fn projectile_guidance_target_for_slot(
        &self,
        source_entity_index: u16,
    ) -> Option<ProjectileGuidanceTarget> {
        // Guidance is sourced exclusively from the complete typed turn-start
        // projection. External rows remain available to the immediate
        // map-chain collision path, but cannot bypass remc2 class/model list
        // admission or substitute different geometry for an admitted row.
        self.resolved_targeting_source_view(source_entity_index)
            .filter(|view| view.active && view.life >= 0)
            .map(|view| ProjectileGuidanceTarget {
                entity_index: source_entity_index,
                source_id: view.source_id,
                top_position: collision_target_top(view.position, view.collision_vertical_offset),
            })
    }

    pub(super) fn fireball_guidance_targets(
        &self,
        owner_entity_index: u16,
    ) -> Vec<ProjectileGuidanceTarget> {
        let mut targets = Vec::new();
        // `sub_67CB0` model zero walks creature model lists 0..28 (except
        // model 22) after the player list. `UpdateEntities_57730` rebuilds
        // every model list by scanning arena rows 1..999 on each source turn.
        for source_entity_index in self.arena.targeting.players() {
            let Some(view) = self.resolved_targeting_source_view(source_entity_index) else {
                continue;
            };
            if view.active
                && view.life >= 0
                && view.source_id != owner_entity_index
                && view.control_flags & 0x20 == 0
                && let Some(target) = self.projectile_guidance_target_for_slot(source_entity_index)
            {
                targets.push(target);
            }
        }
        for model in 0_u8..29 {
            if model == 22 {
                continue;
            }
            for source_entity_index in self.arena.targeting.class_5_model(model) {
                let Some(view) = self.resolved_targeting_source_view(source_entity_index) else {
                    continue;
                };
                let owned_stage_row = self.actors.iter().any(|actor| {
                    actor.source_entity_index == source_entity_index
                        && actor.stage_var_2 == 14
                        && actor.owner_id.cast_unsigned() == owner_entity_index
                });
                if view.active
                    && view.life >= 0
                    && view.source_id != owner_entity_index
                    && !owned_stage_row
                    && let Some(target) =
                        self.projectile_guidance_target_for_slot(source_entity_index)
                {
                    targets.push(target);
                }
            }
        }
        targets
    }

    pub(super) fn possession_guidance_targets(
        &self,
        owner_entity_index: u16,
    ) -> Vec<ProjectileGuidanceTarget> {
        // `UpdateEntities_57730` also rebuilds the mana and model-45
        // building lists in ascending arena order. `sub_67CB0` traverses all
        // mana rows first, then all eligible buildings.
        let mut mana_targets = self
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active && sphere.owner_entity_index != owner_entity_index)
            .map(|sphere| ProjectileGuidanceTarget {
                entity_index: sphere.source_entity_index,
                source_id: sphere.owner_entity_index,
                top_position: collision_target_top(sphere.position, sphere.collision_yaw),
            })
            .collect::<Vec<_>>();
        mana_targets.sort_unstable_by_key(|target| target.entity_index);

        let mut building_targets = self
            .initial_possession_targets
            .iter()
            .filter(|target| {
                target.active
                    && self
                        .possessed_buildings
                        .iter()
                        .find(|building| building.entity_index == target.entity_index)
                        .map_or(0, |building| building.owner_entity_index)
                        != owner_entity_index
            })
            .map(|target| ProjectileGuidanceTarget {
                entity_index: target.entity_index,
                source_id: self
                    .possessed_buildings
                    .iter()
                    .find(|building| building.entity_index == target.entity_index)
                    .map(|building| building.owner_entity_index)
                    .filter(|source_id| *source_id != 0)
                    .or_else(|| {
                        self.initial_source_collision_targets
                            .iter()
                            .find(|candidate| candidate.target.entity_index == target.entity_index)
                            .map(|candidate| candidate.source_id)
                    })
                    .unwrap_or(target.entity_index),
                top_position: collision_target_top(
                    target.position,
                    target.collision_vertical_offset,
                ),
            })
            .collect::<Vec<_>>();
        building_targets.sort_unstable_by_key(|target| target.entity_index);

        mana_targets.into_iter().chain(building_targets).collect()
    }

    pub(super) fn fireball_collision_candidates(
        &self,
        player: &FlightState,
    ) -> Vec<ProjectileCollisionCandidate> {
        let mut candidates = self
            .initial_source_collision_targets
            .iter()
            .filter(|candidate| {
                self.imported_source_slot_is_live(candidate.target.entity_index)
                    && candidate.target.active
            })
            .map(|candidate| ProjectileCollisionCandidate {
                entity_index: candidate.target.entity_index,
                source_id: candidate.source_id,
                position: candidate.target.position,
                collision_half_width: candidate.target.collision_half_width,
                collision_vertical_offset: candidate.target.collision_vertical_offset,
                collision_half_height: candidate.target.collision_half_height,
                kind: ProjectileCollisionKind::Reset,
            })
            .collect::<Vec<_>>();
        let mut upsert = |candidate: ProjectileCollisionCandidate| {
            if let Some(existing) = candidates
                .iter_mut()
                .find(|existing| existing.entity_index == candidate.entity_index)
            {
                *existing = candidate;
            } else {
                candidates.push(candidate);
            }
        };

        upsert(ProjectileCollisionCandidate {
            entity_index: player.entity_index,
            source_id: player.entity_index,
            position: player.position,
            collision_half_width: PLAYER_COLLISION_HALF_WIDTH,
            collision_vertical_offset: PLAYER_COLLISION_VERTICAL_OFFSET,
            collision_half_height: PLAYER_COLLISION_HALF_HEIGHT,
            kind: ProjectileCollisionKind::Player,
        });
        for target in self
            .external_collision_targets
            .iter()
            .filter(|target| target.active)
        {
            upsert(ProjectileCollisionCandidate {
                entity_index: target.entity_index,
                source_id: target.entity_index,
                position: target.position,
                collision_half_width: target.collision_half_width,
                collision_vertical_offset: target.collision_vertical_offset,
                collision_half_height: target.collision_half_height,
                kind: ProjectileCollisionKind::External,
            });
        }
        for house in self.authored_houses() {
            if !house.active {
                continue;
            }
            upsert(ProjectileCollisionCandidate {
                entity_index: house.entity_index,
                source_id: house.source_id,
                position: house.position,
                collision_half_width: house.collision_half_width,
                collision_vertical_offset: house.collision_vertical_offset,
                collision_half_height: house.collision_half_height,
                kind: ProjectileCollisionKind::Building,
            });
        }
        for actor in self.actors.iter().filter(|actor| {
            actor.active
                && actor.source_entity_index != 0
                && !actor.collected
                && matches!(
                    actor.kind,
                    Level1ActorKind::Archer
                        | Level1ActorKind::Firefly
                        | Level1ActorKind::MultipartHead
                        | Level1ActorKind::ExperienceScroll
                        | Level1ActorKind::ExitTarget
                        | Level1ActorKind::Tree
                        | Level1ActorKind::Stone
                )
        }) {
            upsert(ProjectileCollisionCandidate {
                entity_index: actor.source_entity_index,
                source_id: actor.source_entity_index,
                position: actor.position,
                collision_half_width: actor.collision_half_width,
                collision_vertical_offset: actor.collision_vertical_offset,
                collision_half_height: actor.collision_half_height,
                kind: ProjectileCollisionKind::Actor,
            });
        }
        for resident in self
            .dynamic_residents()
            .filter(|resident| resident.active && resident.life >= 0)
        {
            upsert(ProjectileCollisionCandidate {
                entity_index: resident.source_entity_index,
                source_id: resident.source_entity_index,
                position: resident.position,
                collision_half_width: resident.collision_half_width,
                collision_vertical_offset: resident.collision_vertical_offset,
                collision_half_height: resident.collision_half_height,
                kind: ProjectileCollisionKind::Actor,
            });
        }
        for segment in self
            .multipart_segments
            .iter()
            .filter(|segment| segment.active)
        {
            upsert(ProjectileCollisionCandidate {
                entity_index: segment.source_entity_index,
                source_id: segment.owner_id.cast_unsigned(),
                position: segment.position,
                collision_half_width: segment.collision_half_width,
                collision_vertical_offset: 0,
                collision_half_height: segment.collision_half_height,
                kind: ProjectileCollisionKind::MultipartSegment,
            });
        }
        for sphere in self.mana_spheres.iter().filter(|sphere| sphere.active) {
            upsert(ProjectileCollisionCandidate {
                entity_index: sphere.source_entity_index,
                source_id: sphere.source_entity_index,
                position: sphere.position,
                collision_half_width: sphere.collision_pitch,
                collision_vertical_offset: sphere.collision_yaw,
                collision_half_height: sphere.collision_fov,
                kind: ProjectileCollisionKind::ManaSphere,
            });
        }
        if self.castle_exists && self.castle_source_entity_index != 0 {
            upsert(ProjectileCollisionCandidate {
                entity_index: self.castle_source_entity_index,
                source_id: self.castle_owner_entity_index,
                position: self.castle_position,
                collision_half_width: CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                collision_vertical_offset: CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
                collision_half_height: CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT,
                kind: ProjectileCollisionKind::Castle,
            });
        }
        if let Some(carrier) = self.mana_carrier.filter(|carrier| carrier.active) {
            upsert(ProjectileCollisionCandidate {
                entity_index: carrier.source_entity_index,
                source_id: carrier.owner_entity_index,
                position: carrier.position,
                collision_half_width: MANA_CARRIER_COLLISION_HALF_WIDTH,
                collision_vertical_offset: MANA_CARRIER_COLLISION_VERTICAL_OFFSET,
                collision_half_height: MANA_CARRIER_COLLISION_HALF_HEIGHT,
                kind: ProjectileCollisionKind::ManaCarrier,
            });
        }
        candidates
    }

    pub(super) fn step_projectile_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_slot: u16,
    ) {
        // Owner-data sessions arrive with the exact reset chains. Rows
        // allocated after reset are inserted at the source head in allocation
        // order; this also gives focused synthetic tests the same deterministic
        // topology without a presentation session.
        let fireball_collision_candidates = self.fireball_collision_candidates(player);
        let mut collision_rows = fireball_collision_candidates
            .iter()
            .map(|candidate| RenderableMapSeed {
                entity_index: candidate.entity_index,
                active: true,
                x: candidate.position.x,
                y: candidate.position.y,
            })
            .collect::<Vec<_>>();
        // Synthetic templates do not have the complete reset collision
        // projection, but focused Possession tests still need their supplied
        // building rows in the same source-map traversal.
        collision_rows.extend(self.initial_possession_targets.iter().filter_map(|target| {
            target.active.then_some(RenderableMapSeed {
                entity_index: target.entity_index,
                active: true,
                x: target.position.x,
                y: target.position.y,
            })
        }));
        collision_rows.sort_unstable_by_key(|seed| seed.entity_index);
        collision_rows.dedup_by_key(|seed| seed.entity_index);
        for seed in collision_rows {
            self.arena
                .map_chains
                .sync_entity(seed)
                .expect("Level 1 collision source slot fits the source map");
        }
        let fireball_owner_entity_index = self
            .projectiles
            .iter()
            .find(|projectile| projectile.source_entity_index() == source_slot)
            .and_then(|projectile| match projectile {
                Level1Projectile::PlayerFireball(projectile) => Some(projectile.owner_entity_index),
                _ => None,
            })
            .unwrap_or_default();
        let fireball_guidance_targets = self.fireball_guidance_targets(fireball_owner_entity_index);
        let possession_owner_entity_index = self
            .projectiles
            .iter()
            .find(|projectile| projectile.source_entity_index() == source_slot)
            .and_then(|projectile| match projectile {
                Level1Projectile::Possession(projectile) => Some(projectile.owner_entity_index),
                _ => None,
            });
        let possession_guidance_targets = possession_owner_entity_index
            .map(|owner| self.possession_guidance_targets(owner))
            .unwrap_or_default();
        let possession_collision_targets = possession_owner_entity_index
            .map(|owner| {
                self.initial_possession_targets
                    .iter()
                    .copied()
                    .filter(|target| {
                        self.possessed_buildings
                            .iter()
                            .find(|building| building.entity_index == target.entity_index)
                            .map_or(0, |building| building.owner_entity_index)
                            != owner
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let possession_collision_target_source_ids = possession_collision_targets
            .iter()
            .map(|target| {
                let source_id = self
                    .possessed_buildings
                    .iter()
                    .find(|building| building.entity_index == target.entity_index)
                    .map(|building| building.owner_entity_index)
                    .filter(|source_id| *source_id != 0)
                    .or_else(|| {
                        self.initial_source_collision_targets
                            .iter()
                            .find(|candidate| candidate.target.entity_index == target.entity_index)
                            .map(|candidate| candidate.source_id)
                    })
                    .unwrap_or(target.entity_index);
                (target.entity_index, source_id)
            })
            .collect::<Vec<_>>();
        let archer_sound_source_slot =
            self.projectiles
                .iter()
                .find_map(|projectile| match projectile {
                    Level1Projectile::ArcherArrow(projectile)
                        if projectile.source_entity_index == source_slot
                            && projectile.active
                            && !projectile.sound_initialized =>
                    {
                        Some(projectile.source_entity_index)
                    }
                    _ => None,
                });
        let archer_sound_random_state = archer_sound_source_slot.map(|source_entity_index| {
            self.advance_global_rng(source_entity_index, GlobalRngSite::ArcherArrowSound);
            self.global_rng
        });
        let impacts = &mut self.impacts;
        let castle_associations = &mut self.castle_associations;
        let mana_spheres = &mut self.mana_spheres;
        let events = &mut self.events;
        let death_bursts = &mut self.death_bursts;
        let ambient_entities = &mut self.ambient_entities;
        let global_rng = self.global_rng;
        let arena = &mut self.arena;

        let mut next_effect_id = self.next_effect_id;
        let mut fireball_experience_awards = 0_i32;
        let mut possession_experience_awards = 0_i32;
        let mut projectile_accuracy_attempt_awards = 0_i32;
        let mut projectile_accuracy_hit_awards = 0_i32;
        let player_damage = Vec::new();
        let mut archer_damage = Vec::new();
        let mut castle_root_request = None;
        let mut possession_impact_request = None;
        let mut association_map_seeds = Vec::new();
        let mut castle_rejected = false;
        let mut castle_holder_reset = false;
        for projectile in &mut self.projectiles {
            if projectile.source_entity_index() != source_slot {
                continue;
            }
            match projectile {
                Level1Projectile::PlayerFireball(projectile) => {
                    if !projectile.active {
                        continue;
                    }
                    if !projectile.acquisition_initialized {
                        projectile.acquisition_initialized = true;
                        if let Some(target) = best_projectile_guidance_target(
                            projectile.position,
                            projectile.yaw,
                            projectile.pitch,
                            fireball_guidance_targets.iter().copied().filter(|target| {
                                target.entity_index != projectile.owner_entity_index
                            }),
                        ) {
                            projectile.target_entity_index = target.entity_index;
                            let (desired_yaw, desired_pitch) = projectile_guidance_angles(
                                projectile.position,
                                target.top_position,
                            );
                            projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                                projectile.yaw,
                                desired_yaw,
                                FIREBALL_INITIAL_YAW_TURN_LIMIT,
                            )) & 0x07ff;
                            // `sub_65C20` copies the acquired vertical aim
                            // directly on the first update.
                            projectile.pitch = desired_pitch;
                        }
                    } else if projectile.target_entity_index != 0
                        && let Some(target) = fireball_guidance_targets
                            .iter()
                            .find(|target| target.entity_index == projectile.target_entity_index)
                    {
                        let (desired_yaw, desired_pitch) =
                            projectile_guidance_angles(projectile.position, target.top_position);
                        projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                            projectile.yaw,
                            desired_yaw,
                            FIREBALL_HOMING_YAW_TURN_LIMIT,
                        )) & 0x07ff;
                        projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                            projectile.pitch,
                            desired_pitch,
                            FIREBALL_HOMING_PITCH_TURN_LIMIT,
                        )) & 0x07ff;
                    }
                    let previous = projectile.position;
                    move_entity(
                        &mut projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.speed,
                    );
                    let collision_hit = first_fireball_source_map_hit(
                        &mut arena.map_chains,
                        projectile.position,
                        projectile.owner_entity_index,
                        &fireball_collision_candidates,
                    );
                    let hit_position = collision_hit.map(|hit| hit.position);
                    let hit_entity = hit_position.is_some();
                    let ground = world.ground_height(projectile.position);
                    let terrain_hit = projectile.position.z < ground;
                    let old_life = projectile.life_ticks;
                    if hit_position.is_none() && !terrain_hit {
                        projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                        if old_life != 0 {
                            continue;
                        }
                    }
                    if let Some(position) = hit_position {
                        projectile.position = position;
                    } else if terrain_hit {
                        projectile.position = previous;
                        projectile.position.z = ground;
                        if world.material_mask(projectile.position) == 1 {
                            let splash_id = next_effect_id;
                            if let Some(source_entity_index) = arena
                                .allocate_event(
                                    SourceOccupant::WaterSplash(splash_id),
                                    global_rng,
                                    death_bursts,
                                    ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_dynamic_source_record(
                                    &mut arena.slots,
                                    source_entity_index,
                                    SourceOccupant::WaterSplash(splash_id),
                                    self.global_rng,
                                );
                                next_effect_id = next_effect_id.wrapping_add(1).max(1);
                                impacts.push(FireballImpact {
                                    id: splash_id,
                                    source_entity_index,
                                    source_projectile_id: projectile.id,
                                    owner_entity_index: projectile.owner_entity_index,
                                    external_target_entity_index: 0,
                                    model: WATER_SPLASH_MODEL,
                                    position: projectile.position,
                                    payload: 0,
                                    life_ticks: 8,
                                    entity_rng: arena.slots[usize::from(source_entity_index)]
                                        .entity_rng,
                                    vertical_velocity: 0,
                                    phase: 0,
                                    animation_frame: 0,
                                    damage_submitted: false,
                                    active: true,
                                });
                            }
                            // Water disables the projectile even when the
                            // model-5 child cannot be allocated.
                            projectile.active = false;
                            continue;
                        }
                    }
                    {
                        let impact_id = next_effect_id;
                        if let Some(source_entity_index) = arena
                            .allocate_event(
                                SourceOccupant::FireballImpact(impact_id),
                                global_rng,
                                death_bursts,
                                ambient_entities,
                            )
                            .map(|allocation| allocation.slot)
                        {
                            bind_dynamic_source_record(
                                &mut arena.slots,
                                source_entity_index,
                                SourceOccupant::FireballImpact(impact_id),
                                self.global_rng,
                            );
                            next_effect_id = next_effect_id.wrapping_add(1).max(1);
                            impacts.push(FireballImpact {
                                id: impact_id,
                                source_entity_index,
                                source_projectile_id: projectile.id,
                                owner_entity_index: projectile.owner_entity_index,
                                external_target_entity_index: collision_hit
                                    .filter(|hit| hit.kind == ProjectileCollisionKind::External)
                                    .map_or(0, |hit| hit.entity_index),
                                model: FIREBALL_IMPACT_MODEL,
                                position: projectile.position,
                                payload: projectile.payload,
                                life_ticks: 8,
                                entity_rng: arena.slots[usize::from(source_entity_index)]
                                    .entity_rng,
                                vertical_velocity: 0,
                                phase: 0,
                                animation_frame: 0,
                                damage_submitted: false,
                                active: true,
                            });
                            projectile.active = false;
                            if hit_entity {
                                fireball_experience_awards =
                                    fireball_experience_awards.saturating_add(1);
                            }
                        }
                    }
                }
                Level1Projectile::ArcherArrow(projectile) => {
                    if !projectile.active {
                        continue;
                    }
                    if !projectile.sound_initialized {
                        projectile.sound_initialized = true;
                        mark_source_audio_call(SourceAudioCallTag::ArcherArrowLaunch);
                        debug_assert_eq!(
                            archer_sound_source_slot,
                            Some(projectile.source_entity_index)
                        );
                        let random_state = archer_sound_random_state
                            .expect("active first Archer-arrow dispatch stores its sound draw");
                        events.push(Level1MissionEvent::ArcherArrowSound {
                            #[cfg(test)]
                            audio_site: crate::MissionAudioSite::ArcherArrow,
                            projectile_id: projectile.id,
                            sound_id: 33 + (random_state & 1) as u16,
                            source_entity_index: projectile.source_entity_index,
                            position: projectile.position,
                            random_state,
                        });
                    }

                    let collision_hit = first_archer_arrow_source_map_hit(
                        &mut arena.map_chains,
                        projectile.position,
                        projectile.owner_entity_index,
                        &fireball_collision_candidates,
                    );
                    let mut predicted = projectile.position;
                    move_entity(
                        &mut predicted,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.speed,
                    );
                    let terrain_hit = predicted.z < world.ground_height(predicted);
                    let old_life = projectile.life_ticks;
                    projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                    if !terrain_hit && old_life != 0 && collision_hit.is_none() {
                        projectile.position = predicted;
                        continue;
                    }
                    if let Some(hit) = collision_hit {
                        projectile.position = hit.position;
                        archer_damage.push((
                            hit.entity_index,
                            projectile.payload,
                            projectile.owner_entity_index,
                        ));
                    }
                    projectile.active = false;
                }
                Level1Projectile::FireflyFireball(projectile) => {
                    if !projectile.active {
                        continue;
                    }
                    if projectile.target_entity_index == player.entity_index {
                        let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
                            projectile.position,
                            player.position,
                        ));
                        let desired_pitch = pitch_for_delta(
                            i32::try_from(horizontal).expect("legacy XY distance fits i32"),
                            i32::from(player.position.z.wrapping_sub(projectile.position.z)),
                        );
                        projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                            projectile.pitch,
                            desired_pitch,
                            FIREFLY_FIREBALL_PITCH_TURN_LIMIT,
                        )) & 0x07ff;
                    }

                    let previous = projectile.position;
                    move_entity(
                        &mut projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.speed,
                    );
                    let collision_hit = first_fireball_source_map_hit(
                        &mut arena.map_chains,
                        projectile.position,
                        projectile.owner_entity_index,
                        &fireball_collision_candidates,
                    );
                    let hit_position = collision_hit.map(|hit| hit.position);
                    let ground = world.ground_height(projectile.position);
                    let terrain_hit = projectile.position.z < ground;
                    let old_life = projectile.life_ticks;
                    if hit_position.is_none() && !terrain_hit {
                        projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                        if old_life != 0 {
                            continue;
                        }
                    }
                    if let Some(position) = hit_position {
                        projectile.position = position;
                    } else if terrain_hit {
                        projectile.position = previous;
                        projectile.position.z = ground;
                        if world.material_mask(projectile.position) == 1 {
                            let splash_id = next_effect_id;
                            if let Some(source_entity_index) = arena
                                .allocate_event(
                                    SourceOccupant::WaterSplash(splash_id),
                                    global_rng,
                                    death_bursts,
                                    ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_dynamic_source_record(
                                    &mut arena.slots,
                                    source_entity_index,
                                    SourceOccupant::WaterSplash(splash_id),
                                    self.global_rng,
                                );
                                next_effect_id = next_effect_id.wrapping_add(1).max(1);
                                impacts.push(FireballImpact {
                                    id: splash_id,
                                    source_entity_index,
                                    source_projectile_id: projectile.id,
                                    owner_entity_index: projectile.owner_entity_index,
                                    external_target_entity_index: 0,
                                    model: WATER_SPLASH_MODEL,
                                    position: projectile.position,
                                    payload: 0,
                                    life_ticks: 8,
                                    entity_rng: arena.slots[usize::from(source_entity_index)]
                                        .entity_rng,
                                    vertical_velocity: 0,
                                    phase: 0,
                                    animation_frame: 0,
                                    damage_submitted: false,
                                    active: true,
                                });
                            }
                            projectile.active = false;
                            continue;
                        }
                    }
                    let impact_id = next_effect_id;
                    if let Some(source_entity_index) = arena
                        .allocate_event(
                            SourceOccupant::FireballImpact(impact_id),
                            global_rng,
                            death_bursts,
                            ambient_entities,
                        )
                        .map(|allocation| allocation.slot)
                    {
                        bind_dynamic_source_record(
                            &mut arena.slots,
                            source_entity_index,
                            SourceOccupant::FireballImpact(impact_id),
                            self.global_rng,
                        );
                        next_effect_id = next_effect_id.wrapping_add(1).max(1);
                        impacts.push(FireballImpact {
                            id: impact_id,
                            source_entity_index,
                            source_projectile_id: projectile.id,
                            owner_entity_index: projectile.owner_entity_index,
                            external_target_entity_index: collision_hit
                                .filter(|hit| hit.kind == ProjectileCollisionKind::External)
                                .map_or(0, |hit| hit.entity_index),
                            model: FIREBALL_IMPACT_MODEL,
                            position: projectile.position,
                            payload: projectile.payload,
                            life_ticks: 8,
                            entity_rng: arena.slots[usize::from(source_entity_index)].entity_rng,
                            vertical_velocity: 0,
                            phase: 0,
                            animation_frame: 0,
                            damage_submitted: false,
                            active: true,
                        });
                        projectile.active = false;
                    }
                }
                Level1Projectile::CastleBuild(projectile) => {
                    if !projectile.active {
                        continue;
                    }
                    if projectile.association_target_entity_index != 0 {
                        if self.castle_exists
                            && projectile.association_target_entity_index
                                == self.castle_source_entity_index
                        {
                            projectile.target = self.castle_position;
                            let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
                                projectile.position,
                                projectile.target,
                            ));
                            let desired_yaw = i16::try_from(heading_for_positions(
                                projectile.position,
                                projectile.target,
                            ))
                            .expect("11-bit Castle heading");
                            let desired_pitch = pitch_for_delta(
                                i32::try_from(horizontal).expect("Castle target distance fits i32"),
                                i32::from(projectile.target.z.wrapping_sub(projectile.position.z)),
                            );
                            projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                                projectile.yaw,
                                desired_yaw,
                                CASTLE_PROJECTILE_TURN_LIMIT,
                            )) & 0x07ff;
                            projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                                projectile.pitch,
                                desired_pitch,
                                CASTLE_PROJECTILE_TURN_LIMIT,
                            )) & 0x07ff;
                            projectile.speed =
                                approach_i16_by(projectile.speed, CASTLE_PROJECTILE_SPEED, 2);
                            move_entity(
                                &mut projectile.position,
                                projectile.yaw,
                                projectile.pitch,
                                projectile.speed,
                            );
                            let collided = source_entities_overlap(
                                projectile.position,
                                CASTLE_PROJECTILE_COLLISION_HALF_WIDTH,
                                CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET,
                                CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT,
                                self.castle_position,
                                CASTLE_STAGE_ONE_COLLISION_HALF_WIDTH,
                                CASTLE_STAGE_ONE_COLLISION_VERTICAL_OFFSET,
                                CASTLE_STAGE_ONE_COLLISION_HALF_HEIGHT,
                            );
                            let impact = if collided {
                                projectile.position = self.castle_position;
                                true
                            } else {
                                let ground = world.ground_height(projectile.position);
                                if ground > projectile.position.z {
                                    projectile.position.z = ground;
                                    true
                                } else {
                                    projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                                    projectile.life_ticks < 0
                                }
                            };
                            if !impact {
                                continue;
                            }
                            let association_id = next_effect_id;
                            if let Some(association_slot) = arena
                                .allocate_event(
                                    SourceOccupant::CastleAssociation(association_id),
                                    global_rng,
                                    death_bursts,
                                    ambient_entities,
                                )
                                .map(|allocation| allocation.slot)
                            {
                                bind_castle_association(
                                    association_slot,
                                    &mut arena.slots,
                                    castle_associations,
                                    &mut next_effect_id,
                                    global_rng,
                                    projectile.owner_entity_index,
                                    projectile.position,
                                );
                                association_map_seeds.push(RenderableMapSeed {
                                    entity_index: association_slot,
                                    active: true,
                                    x: projectile.position.x,
                                    y: projectile.position.y,
                                });
                                projectile.active = false;
                            } else {
                                // `CastCastleProjectile_66B30` calls
                                // `sub_5F890(caster, 0)` but leaves the class-9
                                // projectile live so its 10/43 allocation retries.
                                castle_holder_reset = true;
                            }
                            continue;
                        }
                        // A dead `word_0x96` target enters `sub_66D00` in the
                        // same source dispatch. Re-arm its one-time placement
                        // check and preserve the projectile's current heading.
                        projectile.association_target_entity_index = 0;
                        projectile.placement_checked = false;
                    }
                    if !projectile.placement_checked {
                        projectile.placement_checked = true;
                        let placement_rejection = castle_placement_rejection(
                            world,
                            projectile.position,
                            &self.initial_castle_blockers,
                            &self.initial_building_blockers,
                        );
                        if placement_rejection.is_some() {
                            projectile.active = false;
                            castle_rejected = true;
                            events.push(Level1MissionEvent::CastlePlacementRejected {
                                projectile_id: projectile.id,
                            });
                        }
                        // `sub_66D00` returns immediately after this one-time
                        // validity check; movement begins on the next update.
                        continue;
                    }

                    let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
                        projectile.position,
                        projectile.target,
                    ));
                    let desired_yaw = i16::try_from(heading_for_positions(
                        projectile.position,
                        projectile.target,
                    ))
                    .expect("11-bit Castle heading");
                    let desired_pitch = pitch_for_delta(
                        i32::try_from(horizontal).expect("Castle target distance fits i32"),
                        i32::from(projectile.target.z.wrapping_sub(projectile.position.z)),
                    );
                    projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                        projectile.yaw,
                        desired_yaw,
                        CASTLE_PROJECTILE_TURN_LIMIT,
                    )) & 0x07ff;
                    projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                        projectile.pitch,
                        desired_pitch,
                        CASTLE_PROJECTILE_TURN_LIMIT,
                    )) & 0x07ff;
                    projectile.speed =
                        approach_i16_by(projectile.speed, CASTLE_PROJECTILE_SPEED, 2);
                    move_entity(
                        &mut projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.speed,
                    );

                    let ground = world.ground_height(projectile.position);
                    let terrain_hit = ground > projectile.position.z;
                    projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                    let expired = projectile.life_ticks < 0;
                    let placement_blocked = !castle_placement_valid(
                        world,
                        projectile.position,
                        &self.initial_castle_blockers,
                        &self.initial_building_blockers,
                    );
                    if !terrain_hit && !expired && !placement_blocked {
                        continue;
                    }

                    if placement_blocked && !self.castle_exists {
                        // The fixed-axis route backs up one movement step from
                        // the first invalid footprint before creating 3/2.
                        move_entity(
                            &mut projectile.position,
                            (projectile.yaw + 1_024) & 0x07ff,
                            projectile.pitch,
                            projectile.speed,
                        );
                    }
                    projectile.position.z = world.ground_height(projectile.position);
                    castle_root_request = Some((
                        projectile.id,
                        projectile.position,
                        projectile.owner_entity_index,
                    ));
                }
                Level1Projectile::Possession(projectile) => {
                    if !projectile.active {
                        continue;
                    }
                    // `sub_674C0` captures `Entities[word_0x96]` on entry,
                    // before `sub_67CB0` can acquire the first target. Both
                    // later `sub_65780` calls compare against that original
                    // pointer, not the projectile's newly written target.
                    let entry_accuracy_target_source_id = possession_guidance_targets
                        .iter()
                        .find(|target| target.entity_index == projectile.target_entity_index)
                        .map(|target| target.source_id);
                    if !projectile.acquisition_initialized {
                        projectile.acquisition_initialized = true;
                        if let Some(target) = best_projectile_guidance_target(
                            projectile.position,
                            projectile.yaw,
                            projectile.pitch,
                            possession_guidance_targets.iter().copied(),
                        ) {
                            projectile.target_entity_index = target.entity_index;
                            let (desired_yaw, desired_pitch) = projectile_guidance_angles(
                                projectile.position,
                                target.top_position,
                            );
                            // `CastPosses_65F60` copies both acquired angles
                            // directly on the first update.
                            projectile.yaw = desired_yaw;
                            projectile.pitch = desired_pitch;
                        }
                    } else if projectile.target_entity_index != 0
                        && let Some(target) = possession_guidance_targets
                            .iter()
                            .find(|target| target.entity_index == projectile.target_entity_index)
                    {
                        let (desired_yaw, desired_pitch) =
                            projectile_guidance_angles(projectile.position, target.top_position);
                        projectile.yaw = projectile.yaw.wrapping_add(turn_toward(
                            projectile.yaw,
                            desired_yaw,
                            PROJECTILE_ACQUISITION_ANGLE,
                        )) & 0x07ff;
                        projectile.pitch = projectile.pitch.wrapping_add(turn_toward(
                            projectile.pitch,
                            desired_pitch,
                            PROJECTILE_ACQUISITION_ANGLE,
                        )) & 0x07ff;
                    }
                    move_entity(
                        &mut projectile.position,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.speed,
                    );
                    let ground = world.ground_height(projectile.position);
                    if ground > projectile.position.z {
                        projectile.position.z = ground;
                    }
                    if let Some(ceiling) = world.ceiling_height(projectile.position) {
                        let ceiling_limit =
                            ceiling.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT);
                        if ceiling_limit < projectile.position.z {
                            projectile.position.z = ceiling_limit;
                        }
                    }
                    let collision_hit = first_possession_source_map_hit(
                        &mut arena.map_chains,
                        *projectile,
                        &possession_collision_targets,
                        &possession_collision_target_source_ids,
                        mana_spheres,
                    );
                    projectile.life_ticks = projectile.life_ticks.wrapping_sub(1);
                    if let Some(hit) = collision_hit {
                        // `CastPosses_65F60` temporarily raises the struck
                        // entity by its collision-axis yaw (`sub_65580`),
                        // copies that position into the projectile, and asks
                        // the 10/12 factory for the short-lived action-12
                        // marker. The marker's live action later writes the
                        // ownership mailbox; the target consumes it only when
                        // its own source slot dispatches.
                        projectile.position = hit.position;
                        projectile.position.z =
                            projectile.position.z.wrapping_add(hit.vertical_offset);
                        let entry_target_matches = entry_accuracy_target_source_id
                            .is_some_and(|source_id| source_id == hit.source_id);
                        possession_impact_request = Some((
                            projectile.id,
                            hit.entity_index,
                            projectile.position,
                            projectile.yaw,
                            projectile.owner_entity_index,
                            projectile.tier,
                            projectile.output_subtype,
                            projectile.attraction_radius_squared,
                            entry_target_matches,
                        ));
                        if projectile.tier != 0 {
                            // Strong Possession's action-18 terminal branch
                            // disables even when either class-10 allocation
                            // fails. Tier zero disables only after its single
                            // output allocation succeeds.
                            projectile.active = false;
                        }
                    } else if projectile.life_ticks < 0 {
                        // Both source terminal branches skip their effect
                        // factories when no real collision row was found.
                        projectile.active = false;
                    }
                }
            }
        }
        if let Some((
            projectile_id,
            target_entity_index,
            position,
            _yaw,
            owner_entity_index,
            tier,
            output_subtype,
            attraction_radius_squared,
            entry_target_matches,
        )) = possession_impact_request
        {
            if tier != 0 {
                let primary_model = if output_subtype == 69 {
                    POSSESSION_STRONG_IMPACT_MODEL
                } else {
                    POSSESSION_IMPACT_MODEL
                };
                let primary_id = next_effect_id;
                let primary_occupant = if primary_model == POSSESSION_STRONG_IMPACT_MODEL {
                    SourceOccupant::StrongPossessionImpact(primary_id)
                } else {
                    SourceOccupant::PossessionImpact(primary_id)
                };
                if let Some(primary_slot) = arena
                    .allocate_event(primary_occupant, global_rng, death_bursts, ambient_entities)
                    .map(|allocation| allocation.slot)
                {
                    bind_dynamic_source_record(
                        &mut arena.slots,
                        primary_slot,
                        primary_occupant,
                        self.global_rng,
                    );
                    next_effect_id = next_effect_id.wrapping_add(1).max(1);
                    impacts.push(FireballImpact {
                        id: primary_id,
                        source_entity_index: primary_slot,
                        source_projectile_id: projectile_id,
                        owner_entity_index,
                        external_target_entity_index: target_entity_index,
                        model: primary_model,
                        position,
                        payload: if primary_model == POSSESSION_STRONG_IMPACT_MODEL {
                            POSSESSION_STRONG_IMPACT_PAYLOAD
                        } else {
                            0
                        },
                        life_ticks: POSSESSION_IMPACT_LIFE,
                        entity_rng: arena.slots[usize::from(primary_slot)].entity_rng,
                        vertical_velocity: 0,
                        phase: 0,
                        animation_frame: 0,
                        damage_submitted: true,
                        active: true,
                    });
                    projectile_accuracy_attempt_awards =
                        projectile_accuracy_attempt_awards.wrapping_add(1);
                    if entry_target_matches {
                        projectile_accuracy_hit_awards =
                            projectile_accuracy_hit_awards.wrapping_add(1);
                    }
                }
            }

            let secondary_id = next_effect_id;
            let secondary_occupant = if tier == 0 {
                SourceOccupant::PossessionImpact(secondary_id)
            } else {
                SourceOccupant::PossessionAttraction(secondary_id)
            };
            if let Some(secondary_slot) = arena
                .allocate_event(
                    secondary_occupant,
                    global_rng,
                    death_bursts,
                    ambient_entities,
                )
                .map(|allocation| allocation.slot)
            {
                bind_dynamic_source_record(
                    &mut arena.slots,
                    secondary_slot,
                    secondary_occupant,
                    self.global_rng,
                );
                next_effect_id = next_effect_id.wrapping_add(1).max(1);
                let (model, payload, life_ticks, entity_rng, vertical_velocity) = if tier == 0 {
                    (
                        POSSESSION_IMPACT_MODEL,
                        0,
                        POSSESSION_IMPACT_LIFE,
                        arena.slots[usize::from(secondary_slot)].entity_rng,
                        0,
                    )
                } else {
                    let entity_rng =
                        next_rng16(arena.slots[usize::from(secondary_slot)].entity_rng);
                    arena.slots[usize::from(secondary_slot)].entity_rng = entity_rng;
                    (
                        POSSESSION_ATTRACTION_MODEL,
                        i32::try_from(attraction_radius_squared)
                            .expect("Possession attraction radius fits i32"),
                        POSSESSION_ATTRACTION_LIFE,
                        entity_rng,
                        256,
                    )
                };
                impacts.push(FireballImpact {
                    id: secondary_id,
                    source_entity_index: secondary_slot,
                    source_projectile_id: projectile_id,
                    owner_entity_index,
                    external_target_entity_index: target_entity_index,
                    model,
                    position,
                    payload,
                    life_ticks,
                    entity_rng,
                    vertical_velocity,
                    phase: 0,
                    animation_frame: 0,
                    damage_submitted: true,
                    active: true,
                });
                projectile_accuracy_attempt_awards =
                    projectile_accuracy_attempt_awards.wrapping_add(1);
                if entry_target_matches {
                    projectile_accuracy_hit_awards = projectile_accuracy_hit_awards.wrapping_add(1);
                }
                possession_experience_awards = possession_experience_awards.saturating_add(1);
                if tier == 0
                    && let Some(Level1Projectile::Possession(projectile)) = self
                        .projectiles
                        .iter_mut()
                        .find(|projectile| projectile.id() == projectile_id)
                {
                    projectile.active = false;
                }
            }
        }
        if let Some((projectile_id, position, owner_entity_index)) = castle_root_request
            && let Some(footprint) = self.castle_stage_one_footprint.as_ref()
            && let Some(castle_source_entity_index) = arena
                .allocate_event(
                    SourceOccupant::CastleRoot(next_effect_id),
                    global_rng,
                    death_bursts,
                    ambient_entities,
                )
                .map(|allocation| allocation.slot)
        {
            let castle_presentation_id = next_effect_id;
            next_effect_id = next_effect_id.wrapping_add(1).max(1);
            bind_dynamic_source_record(
                &mut arena.slots,
                castle_source_entity_index,
                SourceOccupant::CastleRoot(castle_presentation_id),
                self.global_rng,
            );
            arena.slots[usize::from(castle_source_entity_index)].phase =
                castle_source_entity_index as u8;
            let (castle_position, construction_anchor) =
                castle_root_positions(world, footprint, position);
            self.castle_exists = true;
            self.castle_source_entity_index = castle_source_entity_index;
            self.castle_presentation_id = castle_presentation_id;
            self.castle_owner_entity_index = owner_entity_index;
            self.castle_action = CASTLE_ROOT_ACTION;
            self.castle_build_state = 0;
            self.castle_level = 0;
            self.castle_position = castle_position;
            self.castle_construction_anchor = construction_anchor;
            self.castle_life = CASTLE_ROOT_CONSTRUCTOR_LIFE;
            self.castle_max_life = CASTLE_ROOT_CONSTRUCTOR_LIFE;
            self.castle_mana = 0;
            self.castle_mana_capacity = 0;
            self.castle_pending_damage = 0;
            self.castle_pending_attacker = 0;
            self.castle_killer_entity_index = 0;
            self.castle_owner_hit_feedback = 0;
            self.castle_association_owner_entity_index = 0;
            self.castle_association_timer = 0;
            if let Some(Level1Projectile::CastleBuild(projectile)) = self
                .projectiles
                .iter_mut()
                .find(|projectile| projectile.id() == projectile_id)
            {
                projectile.active = false;
            }
        }
        for projectile in self
            .projectiles
            .iter()
            .copied()
            .filter(|projectile| !projectile.active())
        {
            arena.pool.disable_occupant(projectile.source_occupant());
            arena.slots[usize::from(projectile.source_entity_index())].control_flags |=
                SOURCE_DISABLED_FLAG;
        }
        for seed in association_map_seeds {
            self.arena
                .map_chains
                .sync_entity(seed)
                .expect("Castle association source slot fits the source map");
        }
        self.next_effect_id = next_effect_id;
        if castle_rejected || castle_holder_reset {
            self.set_castle_holder_active_value(0);
        }
        if let Some(source_family) =
            self.award_spell_experience(FIREBALL_SPELL_FAMILY, fireball_experience_awards)
        {
            self.emit_ability_improved(source_family, player.position);
        }
        if let Some(source_family) =
            self.award_spell_experience(POSSESSION_SPELL_FAMILY, possession_experience_awards)
        {
            self.emit_ability_improved(source_family, player.position);
        }
        self.projectile_accuracy_attempts = self
            .projectile_accuracy_attempts
            .wrapping_add(projectile_accuracy_attempt_awards);
        self.projectile_accuracy_hits = self
            .projectile_accuracy_hits
            .wrapping_add(projectile_accuracy_hit_awards);
        for (damage, attacker) in player_damage {
            self.submit_player_damage(damage, attacker);
        }
        for (target, damage, attacker) in archer_damage {
            self.submit_archer_arrow_damage(target, damage, attacker);
        }
    }
}
