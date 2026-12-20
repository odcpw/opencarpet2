//! Historical opening mission hashes and their exact field order.

use super::Level1MissionState;
use super::projectiles::Level1Projectile;
use super::source_pool::{AuthoredAllocationState, SourceOccupant};
use crate::campaign::mc2_rules::effects::GROUND_FIRE_MODEL;
use crate::campaign::mc2_rules::player::PLAYER_ACTION_ACTIVE;
use crate::spells::castle::source::CastleCastHand;
use crate::spells::possession::{
    POSSESSION_ATTRACTION_MODEL, POSSESSION_IMPACT_MODEL, POSSESSION_STRONG_IMPACT_MODEL,
};
use crate::world::settlement::HouseConstructionSourceEffect;
use crate::{FlightContext, FlightState};

pub(super) struct Level1Fnv1a64(u64);

impl Level1Fnv1a64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;

    pub(super) const fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }

    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    pub(super) fn u8(&mut self, value: u8) {
        self.bytes(&[value]);
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    fn source_occupant(&mut self, occupant: Option<SourceOccupant>) {
        let (kind, id) = match occupant {
            None => (0, 0),
            Some(SourceOccupant::Reserved) => (1, 0),
            Some(SourceOccupant::ImportedLive) => (2, 0),
            Some(SourceOccupant::Authored(id)) => (3, u32::from(id)),
            Some(SourceOccupant::PlayerFireball(id)) => (4, id),
            Some(SourceOccupant::ArcherArrow(id)) => (5, id),
            Some(SourceOccupant::FireflyFireball(id)) => (6, id),
            Some(SourceOccupant::CastleBuild(id)) => (7, id),
            Some(SourceOccupant::CastleRoot(id)) => (8, id),
            Some(SourceOccupant::CastleConstruction(id)) => (9, id),
            Some(SourceOccupant::Possession(id)) => (10, id),
            Some(SourceOccupant::FireballImpact(id)) => (11, id),
            Some(SourceOccupant::WaterSplash(id)) => (12, id),
            Some(SourceOccupant::ManaSphere(id)) => (13, id),
            Some(SourceOccupant::ManaCarrier(id)) => (14, id),
            Some(SourceOccupant::DeathBurst(id)) => (15, id),
            Some(SourceOccupant::MultipartSegment(id)) => (16, u32::from(id)),
            Some(SourceOccupant::PossessionImpact(id)) => (17, id),
            Some(SourceOccupant::SpeedTrail(id)) => (18, id),
            Some(SourceOccupant::CheckpointSmoke(id)) => (19, id),
            Some(SourceOccupant::Resident {
                source_entity_index,
                model,
                action,
            }) => (
                20,
                u32::from(source_entity_index)
                    | (u32::from(model) << 16)
                    | (u32::from(action) << 24),
            ),
            Some(SourceOccupant::Ambient(id)) => (21, u32::from(id)),
            Some(SourceOccupant::CastleDefense(id)) => (22, id),
            Some(SourceOccupant::CastleDefenseShot(id)) => (23, id),
            Some(SourceOccupant::SpellPickup { family }) => (24, u32::from(family)),
            Some(SourceOccupant::CastleAssociation(id)) => (25, id),
            Some(SourceOccupant::GroundFire(id)) => (26, id),
            Some(SourceOccupant::PossessionAttraction(id)) => (27, id),
            Some(SourceOccupant::StrongPossessionImpact(id)) => (28, id),
            Some(SourceOccupant::PlayerDeathMarker(player_entity_index)) => {
                (29, u32::from(player_entity_index))
            }
        };
        self.u8(kind);
        self.u32(id);
    }

    pub(super) const fn finish(self) -> u64 {
        self.0
    }
}

impl Level1MissionState {
    /// Hash the complete bounded source-arena bookkeeping projection.
    ///
    /// Typed gameplay payloads have their own hashes; this digest pins the
    /// shared ownership, allocation, disable/reclaim, and source-row state
    /// that determines dispatch order and constructor identity. The Speed
    /// trail is source-arena-owned but has no other gameplay digest, so its
    /// complete dispatch payload is included here as well.
    #[must_use]
    pub fn source_arena_hash_v1(&self) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-source-arena-v1\0");
        if !self.mana_spheres.is_empty() {
            hash.bytes(b"mana-sphere-particle-axes\0");
            for sphere in &self.mana_spheres {
                hash.u16(sphere.source_entity_index);
                hash.u16(sphere.particle_index);
                hash.u16(sphere.collision_yaw.cast_unsigned());
                hash.u16(sphere.collision_pitch.cast_unsigned());
                hash.u16(sphere.collision_roll.cast_unsigned());
                hash.u16(sphere.collision_fov.cast_unsigned());
                hash.u16(sphere.roll.cast_unsigned());
                hash.u16(sphere.actual_speed.cast_unsigned());
                if sphere.action != 41 {
                    hash.bytes(b"mana-sphere-current-action\0");
                    hash.u8(sphere.action);
                }
            }
        }
        if !self.player_creature_kills.is_empty() {
            hash.bytes(b"player-creature-kills\0");
            hash.u32(
                u32::try_from(self.player_creature_kills.len()).expect("bounded player count"),
            );
            for (killer, count) in &self.player_creature_kills {
                hash.u16(*killer);
                hash.u32(count.cast_unsigned());
            }
        }
        hash.u32(u32::try_from(self.arena.slots.len()).expect("source arena size fits u32"));
        for (index, record) in self.arena.slots.iter().copied().enumerate() {
            hash.u16(u16::try_from(index).expect("source arena index fits u16"));
            hash.u16(record.index);
            hash.u8(u8::from(record.active));
            hash.u8(record.class);
            hash.u8(record.model);
            hash.u8(record.action);
            hash.u8(record.phase);
            hash.u16(record.entity_rng);
            hash.u32(record.control_flags);
            hash.source_occupant(self.arena.pool.occupants[index]);
            hash.u8(u8::from(self.arena.pool.disabled[index]));
            hash.u8(u8::from(self.arena.pool.replaceable[index]));
            hash.u16(self.arena.ids[index]);
            hash.u32(self.arena.lives[index].cast_unsigned());
            hash.u16(self.arena.building_indices[index].cast_unsigned());
            hash.u16(self.arena.axes[index].x);
            hash.u16(self.arena.axes[index].y);
            hash.u16(self.arena.axes[index].z.cast_unsigned());
            hash.u16(self.arena.house_links[index][0]);
            hash.u16(self.arena.house_links[index][1]);
            hash.u16(self.arena.class_3_action_states[index].cast_unsigned());
        }
        hash.u32(
            u32::try_from(self.arena.pool.free_stack.len()).expect("free stack length fits u32"),
        );
        for slot in &self.arena.pool.free_stack {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.arena.pool.replaceable_stack.len())
                .expect("replaceable stack length fits u32"),
        );
        for slot in &self.arena.pool.replaceable_stack {
            hash.u16(*slot);
        }
        let rebuilt_cursor = i32::try_from(self.arena.pool.replaceable_stack.len())
            .expect("replaceable stack length fits i32")
            - 1;
        if self.arena.pool.raw_replaceable_cursor != rebuilt_cursor {
            hash.bytes(b"raw-replaceable-cursor\0");
            hash.u32(self.arena.pool.raw_replaceable_cursor.cast_unsigned());
        }
        hash.u32(
            u32::try_from(self.arena.pool.replaced_imported_slots.len())
                .expect("replacement queue length fits u32"),
        );
        for slot in &self.arena.pool.replaced_imported_slots {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.arena.pool.replaced_authored_slots.len())
                .expect("authored replacement queue length fits u32"),
        );
        for (slot, authored_index) in &self.arena.pool.replaced_authored_slots {
            hash.u16(*slot);
            hash.u16(*authored_index);
        }
        hash.u32(self.arena.pool.fallback_allocation_count);
        hash.u32(self.source_turn_fallback_allocation_count);
        hash.u8(u8::from(self.group_7_villager_release_pending));
        hash.u32(self.class_5_census);
        hash.u32(self.source_pool_rebuild_count);
        hash.u32(
            u32::try_from(self.stage_group_broadcasts.len())
                .expect("stage broadcast count fits u32"),
        );
        for group in &self.stage_group_broadcasts {
            hash.u16(group.cast_unsigned());
        }
        hash.u32(
            u32::try_from(self.pending_source_slot_releases.len())
                .expect("pending release queue length fits u32"),
        );
        for slot in &self.pending_source_slot_releases {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.reclaimed_imported_source_slots.len())
                .expect("reclaimed imported queue length fits u32"),
        );
        for slot in &self.reclaimed_imported_source_slots {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.ambient_entities().count()).expect("ambient entity count fits u32"),
        );
        for ambient in self.ambient_entities() {
            hash.u16(ambient.source_entity_index);
            hash.u16(ambient.parent_entity_index);
            hash.u16(ambient.source_id);
            hash.u16(ambient.position.x);
            hash.u16(ambient.position.y);
            hash.u16(ambient.position.z.cast_unsigned());
            hash.u32(ambient.max_life.cast_unsigned());
            hash.u32(ambient.life.cast_unsigned());
            hash.u32(ambient.control_flags);
            hash.u32(ambient.search_radius);
            hash.u16(ambient.entity_rng);
            hash.u8(ambient.class);
            hash.u8(ambient.model);
            hash.u8(ambient.action);
            hash.u8(ambient.phase);
            hash.u16(ambient.vertical_velocity.cast_unsigned());
            hash.u16(ambient.actual_speed.cast_unsigned());
            hash.u16(ambient.render_parameter_index);
            hash.u8(ambient.animation_frame.cast_unsigned());
            hash.u8(u8::from(ambient.active));
            hash.u8(u8::from(ambient.map_linked));
        }
        hash.u32(
            u32::try_from(self.authored_houses().count()).expect("authored house count fits u32"),
        );
        for house in self.authored_houses() {
            hash.u16(house.entity_index);
            hash.u16(house.source_id);
            hash.u8(u8::from(house.active));
            hash.u32(house.control_flags);
            hash.u32(house.max_life.cast_unsigned());
            hash.u32(house.life.cast_unsigned());
            hash.u32(house.occupants.cast_unsigned());
            hash.u16(house.rng);
            hash.u16(house.position.x);
            hash.u16(house.position.y);
            hash.u16(house.position.z.cast_unsigned());
            hash.u8(house.action);
            hash.u8(house.phase);
            hash.u8(house.xtype);
            hash.u8(house.building_index);
            hash.u16(house.capacity.cast_unsigned());
            hash.u16(house.owner_entity_index);
            hash.u16(house.parameter.life_mana_scalar);
            hash.u8(house.parameter.flags);
            hash.u8(house.parameter.destruction_successor);
        }
        let authored_impacts = self
            .impacts
            .iter()
            .filter(|impact| impact.id & 0x8000_0000 != 0)
            .collect::<Vec<_>>();
        hash.u32(u32::try_from(authored_impacts.len()).expect("authored impact count fits u32"));
        for impact in authored_impacts {
            hash.u32(impact.id);
            hash.u16(impact.source_entity_index);
            hash.u16(impact.position.x);
            hash.u16(impact.position.y);
            hash.u16(impact.position.z.cast_unsigned());
            hash.u16(impact.life_ticks.cast_unsigned());
            hash.u16(impact.entity_rng);
            hash.u8(impact.animation_frame);
            hash.u8(u8::from(impact.damage_submitted));
            hash.u8(u8::from(impact.active));
        }
        let tiered_possession_count = self
            .projectiles
            .iter()
            .filter(|projectile| {
                matches!(
                    projectile,
                    Level1Projectile::Possession(projectile) if projectile.tier != 0
                )
            })
            .count();
        if tiered_possession_count != 0 {
            hash.bytes(b"tiered-possession-projectiles\0");
            hash.u32(
                u32::try_from(tiered_possession_count)
                    .expect("tiered Possession projectile count fits u32"),
            );
            for projectile in &self.projectiles {
                let Level1Projectile::Possession(projectile) = projectile else {
                    continue;
                };
                if projectile.tier == 0 {
                    continue;
                }
                hash.u32(projectile.id);
                hash.u16(projectile.source_entity_index);
                hash.u16(projectile.owner_entity_index);
                hash.u16(projectile.position.x);
                hash.u16(projectile.position.y);
                hash.u16(projectile.position.z.cast_unsigned());
                hash.u16(projectile.yaw.cast_unsigned());
                hash.u16(projectile.pitch.cast_unsigned());
                hash.u16(projectile.speed.cast_unsigned());
                hash.u16(projectile.life_ticks.cast_unsigned());
                hash.u8(projectile.tier);
                hash.u8(projectile.output_subtype);
                hash.u32(projectile.attraction_radius_squared);
                hash.u16(projectile.target_entity_index);
                hash.u8(u8::from(projectile.acquisition_initialized));
                hash.u8(u8::from(projectile.active));
            }
        }
        if !self.castle_defense_shots.is_empty() {
            hash.bytes(b"castle-defense-shots\0");
            hash.u32(
                u32::try_from(self.castle_defense_shots.len())
                    .expect("castle-defense shot count fits u32"),
            );
            for shot in &self.castle_defense_shots {
                hash.u32(shot.id);
                hash.u16(shot.source_entity_index);
                hash.u16(shot.owner_entity_index);
                hash.u16(shot.target_entity_index);
                hash.u16(shot.position.x);
                hash.u16(shot.position.y);
                hash.u16(shot.position.z.cast_unsigned());
                hash.u16(shot.yaw.cast_unsigned());
                hash.u16(shot.pitch.cast_unsigned());
                hash.u8(shot.spell_family);
                hash.u8(shot.subspell);
                hash.u8(shot.entity_class);
                hash.u8(shot.entity_model);
                hash.u8(shot.entity_action);
                hash.u8(shot.xclass);
                hash.u8(shot.xmodel);
                hash.u16(shot.source_life_ticks.cast_unsigned());
                hash.u8(shot.source_variant_byte);
                hash.u16(shot.source_subspell_index);
                hash.u16(shot.entity_parameter_index);
                hash.u16(shot.particle_parameter_index);
                hash.u16(shot.base_tmap);
                hash.u8(shot.render_mode);
                hash.u16(shot.logical_height);
                hash.u16(shot.speed.cast_unsigned());
                hash.u8(u8::from(shot.first_shot));
                hash.u8(u8::from(shot.active));
            }
        }
        let conditional_effect_count = self
            .impacts
            .iter()
            .filter(|impact| {
                matches!(
                    impact.model,
                    GROUND_FIRE_MODEL
                        | POSSESSION_IMPACT_MODEL
                        | POSSESSION_ATTRACTION_MODEL
                        | POSSESSION_STRONG_IMPACT_MODEL
                )
            })
            .count();
        if conditional_effect_count != 0 {
            hash.bytes(b"conditional-class-10-effects\0");
            hash.u32(
                u32::try_from(conditional_effect_count)
                    .expect("conditional class-10 effect count fits u32"),
            );
            for impact in &self.impacts {
                if !matches!(
                    impact.model,
                    GROUND_FIRE_MODEL
                        | POSSESSION_IMPACT_MODEL
                        | POSSESSION_ATTRACTION_MODEL
                        | POSSESSION_STRONG_IMPACT_MODEL
                ) {
                    continue;
                }
                hash.u32(impact.id);
                hash.u16(impact.source_entity_index);
                hash.u32(impact.source_projectile_id);
                hash.u16(impact.owner_entity_index);
                hash.u16(impact.external_target_entity_index);
                hash.u8(impact.model);
                hash.u16(impact.position.x);
                hash.u16(impact.position.y);
                hash.u16(impact.position.z.cast_unsigned());
                hash.u32(impact.payload.cast_unsigned());
                hash.u16(impact.life_ticks.cast_unsigned());
                hash.u16(impact.entity_rng);
                hash.u16(impact.vertical_velocity.cast_unsigned());
                hash.u32(impact.phase);
                hash.u8(impact.animation_frame);
                hash.u8(u8::from(impact.damage_submitted));
                hash.u8(u8::from(impact.active));
            }
            for sphere in &self.mana_spheres {
                if sphere.assigned_carrier_id == 0 {
                    continue;
                }
                hash.u16(sphere.source_entity_index);
                hash.u32(sphere.assigned_carrier_id);
                hash.u16(sphere.velocity_x.cast_unsigned());
                hash.u16(sphere.velocity_y.cast_unsigned());
            }
        }
        if self.projectile_accuracy_attempts != 0 || self.projectile_accuracy_hits != 0 {
            hash.bytes(b"projectile-accuracy\0");
            hash.u32(self.projectile_accuracy_attempts.cast_unsigned());
            hash.u32(self.projectile_accuracy_hits.cast_unsigned());
        }
        if let Some(distance) = self.pending_ambient_loop_5_distance {
            hash.bytes(b"pending-ambient-loop-5-distance\0");
            hash.u32(distance.cast_unsigned());
        }
        let pending_sphere_possession_count = self
            .mana_spheres
            .iter()
            .filter(|sphere| {
                sphere.incoming_owner_entity_index != 0 || sphere.incoming_possession_payload != 0
            })
            .count();
        if !self.building_mailboxes.is_empty() || pending_sphere_possession_count != 0 {
            hash.bytes(b"possession-mailboxes\0");
            hash.u32(
                u32::try_from(self.building_mailboxes.len())
                    .expect("building mailbox count fits u32"),
            );
            for mailbox in &self.building_mailboxes {
                hash.u16(mailbox.target_entity_index);
                hash.u16(mailbox.owner_entity_index);
                hash.u16(mailbox.payload);
            }
            hash.u32(
                u32::try_from(pending_sphere_possession_count)
                    .expect("sphere possession mailbox count fits u32"),
            );
            for sphere in &self.mana_spheres {
                if sphere.incoming_owner_entity_index == 0
                    && sphere.incoming_possession_payload == 0
                {
                    continue;
                }
                hash.u16(sphere.source_entity_index);
                hash.u16(sphere.incoming_owner_entity_index);
                hash.u32(sphere.incoming_possession_payload);
            }
        }
        let ordinary_sphere_mailboxes = self
            .mana_spheres
            .iter()
            .filter(|sphere| {
                sphere.ordinary_damage_payload != 0 || sphere.ordinary_damage_owner != 0
            })
            .count();
        if ordinary_sphere_mailboxes != 0 {
            hash.bytes(b"mana-sphere-ordinary-damage\0");
            hash.u32(
                u32::try_from(ordinary_sphere_mailboxes).expect("sphere mailbox count fits u32"),
            );
            for sphere in &self.mana_spheres {
                if sphere.ordinary_damage_payload == 0 && sphere.ordinary_damage_owner == 0 {
                    continue;
                }
                hash.u16(sphere.source_entity_index);
                hash.u32(sphere.ordinary_damage_payload.cast_unsigned());
                hash.u16(sphere.ordinary_damage_owner);
            }
        }
        hash.u32(
            u32::try_from(self.authored_allocations.len())
                .expect("authored allocation count fits u32"),
        );
        for allocation in &self.authored_allocations {
            hash.u16(allocation.authored_index);
            hash.u16(allocation.source_entity_index);
            hash.u8(match allocation.state {
                AuthoredAllocationState::Dormant => 0,
                AuthoredAllocationState::Active => 1,
                AuthoredAllocationState::PendingDelete => 2,
                AuthoredAllocationState::Released => 3,
            });
            hash.u8(allocation.phase);
            hash.u8(u8::from(allocation.consumed));
        }
        // Preserve every pre-PLAN-14 digest while still covering the
        // action-34 player timer whenever an Archer actually writes it.
        if self.player_archer_target_ticks != 0 {
            hash.bytes(b"archer-target-ticks\0");
            hash.u16(self.player_archer_target_ticks);
        }
        hash.bytes(b"resident-observation-v1\0");
        hash.u8(self.required_resident_behavior_mask);
        hash.u8(self.observed_resident_behavior_mask);
        hash.u8(self.remaining_resident_behavior_mask());
        hash.u64(self.resident_behavior_observation_digest_v1());
        hash.u32(
            u32::try_from(self.dynamic_residents().count())
                .expect("dynamic resident count fits u32"),
        );
        for resident in self.dynamic_residents() {
            hash.u16(resident.source_entity_index);
            hash.u16(resident.source_id);
            hash.u8(resident.kind as u8);
            hash.u8(resident.class);
            hash.u8(resident.model);
            hash.u8(resident.action);
            hash.u16(resident.position.x);
            hash.u16(resident.position.y);
            hash.u16(resident.position.z.cast_unsigned());
            hash.u32(resident.max_life.cast_unsigned());
            hash.u32(resident.life.cast_unsigned());
            hash.u32(resident.pending_damage.cast_unsigned());
            hash.u16(resident.pending_attacker);
            hash.u16(resident.current_attacker);
            hash.u16(resident.kill_credit_entity);
            hash.u16(resident.entity_rng);
            hash.u16(resident.yaw.cast_unsigned());
            hash.u16(resident.desired_heading.cast_unsigned());
            hash.u16(resident.minimum_speed.cast_unsigned());
            hash.u16(resident.actual_speed.cast_unsigned());
            hash.u16(resident.maximum_speed.cast_unsigned());
            hash.u16(resident.target_entity_index);
            hash.u16(resident.linked_entity_index);
            hash.u16(resident.owner_entity_index);
            hash.u32(resident.reset_counter.cast_unsigned());
            hash.u32(resident.mana.cast_unsigned());
            hash.u8(resident.stage_var_2.cast_unsigned());
            if resident.stage_var_1 != 0
                || resident.stage != Default::default()
                || resident.source_byte_39 != 64
            {
                hash.bytes(b"settlement-stage-v1\0");
                hash.u8(resident.stage_var_1.cast_unsigned());
                hash.u16(resident.stage.parent);
                hash.u16(resident.stage.relation);
                hash.u16(resident.stage.remaining.cast_unsigned());
                hash.u16(resident.stage.duration.cast_unsigned());
                hash.u8(resident.source_byte_39);
            }
            hash.u8(resident.builder_placement_latch);
            hash.u8(u8::from(resident.movement_blocked));
            hash.u8(u8::from(resident.suppress_death_burst));
            hash.u8(resident.phase);
            hash.u16(resident.collision_half_width.cast_unsigned());
            hash.u16(resident.collision_vertical_offset.cast_unsigned());
            hash.u16(resident.collision_half_height.cast_unsigned());
            hash.u16(resident.render_parameter_index);
            hash.u16(resident.base_tmap);
            hash.u8(resident.render_mode);
            hash.u16(resident.logical_height);
            hash.u8(u8::from(resident.active));
            hash.u8(u8::from(resident.visible));
        }
        hash.u32(u32::try_from(self.speed_trails.len()).expect("Speed trail count fits u32"));
        for trail in &self.speed_trails {
            hash.u32(trail.id);
            hash.u16(trail.source_entity_index);
            hash.u16(trail.position.x);
            hash.u16(trail.position.y);
            hash.u16(trail.position.z.cast_unsigned());
            hash.u16(trail.owner_entity_index);
            hash.u8(trail.class);
            hash.u8(trail.model);
            hash.u8(trail.action);
            hash.u16(trail.life.cast_unsigned());
            hash.u8(u8::from(trail.active));
        }
        if !self.spell_acquisition_order.is_empty() {
            hash.bytes(b"spell-acquisition-order\0");
            hash.u32(
                u32::try_from(self.spell_acquisition_order.len())
                    .expect("spell acquisition count fits u32"),
            );
            for source_slot in &self.spell_acquisition_order {
                hash.u16(*source_slot);
            }
        }
        if !self.spell_pickup_hand_overrides.is_empty() {
            hash.bytes(b"spell-pickup-hand-overrides\0");
            hash.u32(
                u32::try_from(self.spell_pickup_hand_overrides.len())
                    .expect("spell pickup hand override count fits u32"),
            );
            for (source_slot, hand_override) in &self.spell_pickup_hand_overrides {
                hash.u16(*source_slot);
                hash.u8(*hand_override);
            }
        }
        if !self.spell_acquisition_hand_overrides.is_empty() {
            hash.bytes(b"spell-acquisition-hand-overrides\0");
            hash.u32(
                u32::try_from(self.spell_acquisition_hand_overrides.len())
                    .expect("spell acquisition hand override count fits u32"),
            );
            for (source_slot, hand_override) in &self.spell_acquisition_hand_overrides {
                hash.u16(*source_slot);
                hash.u8(*hand_override);
            }
        }
        if !self.spell_jar_reward_experience_order.is_empty() {
            hash.bytes(b"spell-jar-reward-experience-order\0");
            hash.u32(
                u32::try_from(self.spell_jar_reward_experience_order.len())
                    .expect("spell jar reward experience count fits u32"),
            );
            for (source_family, amount) in &self.spell_jar_reward_experience_order {
                hash.u8(*source_family);
                hash.u32(amount.cast_unsigned());
            }
        }
        if let Some(profile) = self.active_speed_profile {
            hash.bytes(b"active-speed-profile\0");
            hash.u8(profile.tier.cast_unsigned());
            hash.u16(profile.selector.cast_unsigned());
            hash.u32(profile.mana_cost.cast_unsigned());
            hash.u32(profile.max_mana_requirement.cast_unsigned());
            hash.u16(profile.activation_ticks);
        }
        let mut temporary_spheres = self.mana_spheres.iter()
            .filter(|sphere| sphere.control_flags & crate::world::mana::MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0)
            .collect::<Vec<_>>();
        if !temporary_spheres.is_empty() {
            temporary_spheres.sort_by_key(|sphere| sphere.source_entity_index);
            hash.bytes(b"temporary-mana-sphere-life\0");
            hash.u32(u32::try_from(temporary_spheres.len()).expect("temporary mana sphere count fits u32"));
            for sphere in temporary_spheres {
                hash.u16(sphere.source_entity_index);
                hash.u32(sphere.life.cast_unsigned());
                hash.u32(sphere.max_life.cast_unsigned());
                hash.u32(sphere.control_flags);
            }
        }
        if let Some(hand) = self.pending_castle_cast_hand {
            hash.bytes(b"pending-castle-cast-hand\0");
            hash.u8(match hand {
                CastleCastHand::Left => 1,
                CastleCastHand::Right => 2,
            });
        }
        if !self.castle_associations.is_empty() {
            hash.bytes(b"castle-associations\0");
            hash.u32(
                u32::try_from(self.castle_associations.len())
                    .expect("Castle association count fits u32"),
            );
            for association in &self.castle_associations {
                hash.u32(association.id);
                hash.u16(association.source_entity_index);
                hash.u16(association.owner_entity_index);
                hash.u16(association.position.x);
                hash.u16(association.position.y);
                hash.u16(association.position.z.cast_unsigned());
                hash.u16(association.life.cast_unsigned());
                hash.u32(association.update_count);
                hash.u8(u8::from(association.collision_attempted));
                hash.u8(u8::from(association.active));
            }
        }
        if self.castle_association_owner_entity_index != 0 || self.castle_association_timer != 0 {
            hash.bytes(b"castle-association-link\0");
            hash.u16(self.castle_association_owner_entity_index);
            hash.u16(self.castle_association_timer.cast_unsigned());
        }
        if self.player_action != PLAYER_ACTION_ACTIVE
            || self.player_fall_velocity != 0
            || self.player_action_timer != 0
            || self.player_notification_active
            || self.player_notification_id != 0
            || self.player_notification_state != 0
            || self.player_notification_timer != 0
            || self.player_death_marker.is_some()
            || self
                .player_spell_holder_registry
                .iter()
                .any(|slot| *slot != 0)
            || self.released_spell_holders.iter().any(Option::is_some)
            || !self.player_lifecycle_trace.is_empty()
            || self.player_entity_roll != 0
            || self.player_banished_camera_active
            || self.player_menu_state != 0
            || self.player_menu_close_requested
            || self.player_killer_entity_index != 0
            || self.player_killer_score_awards() != 0
            || self.player_action0_prepared_for_flight
        {
            hash.bytes(b"player-dying-banished-lifecycle\0");
            hash.u8(self.player_action);
            hash.u16(self.player_fall_velocity.cast_unsigned());
            hash.u32(self.player_action_timer.cast_unsigned());
            hash.u8(u8::from(self.player_notification_active));
            hash.u16(self.player_notification_id);
            hash.u8(self.player_notification_state);
            hash.u16(self.player_notification_timer.cast_unsigned());
            hash.u16(self.player_killer_entity_index);
            hash.u32(
                u32::try_from(self.player_scores_by_entity.len())
                    .expect("player score row count fits u32"),
            );
            for (player_entity_index, scores) in &self.player_scores_by_entity {
                hash.u16(*player_entity_index);
                for score in scores {
                    hash.u16(*score);
                }
            }
            hash.u16(self.player_entity_roll.cast_unsigned());
            hash.u8(u8::from(self.player_banished_camera_active));
            hash.u8(self.player_menu_state);
            hash.u8(u8::from(self.player_menu_close_requested));
            for holder in self.player_spell_holder_registry {
                hash.u16(holder);
            }
            for holder in self.released_spell_holders {
                if let Some(holder) = holder {
                    hash.u8(1);
                    hash.u8(holder.family);
                    hash.u16(holder.source_entity_index);
                    hash.u16(holder.position.x);
                    hash.u16(holder.position.y);
                    hash.u16(holder.position.z.cast_unsigned());
                    hash.u8(holder.action);
                    hash.u32(holder.life.cast_unsigned());
                } else {
                    hash.u8(0);
                }
            }
            hash.u32(
                u32::try_from(self.player_lifecycle_trace.len())
                    .expect("player lifecycle trace length fits u32"),
            );
            for entry in &self.player_lifecycle_trace {
                hash.u8(entry.step);
                hash.u32(entry.detail.cast_unsigned());
            }
            if let Some(marker) = self.player_death_marker {
                hash.u8(1);
                hash.u16(marker.source_entity_index);
                hash.u16(marker.trigger_player_entity_index);
                hash.u16(marker.position.x);
                hash.u16(marker.position.y);
                hash.u16(marker.position.z.cast_unsigned());
                hash.u8(marker.dispatch_phase);
                hash.u32(marker.constructor_phase);
                hash.u8(marker.byte_38);
                hash.u32(marker.max_life.cast_unsigned());
                hash.u32(marker.life.cast_unsigned());
                hash.u16(marker.particle_parameter_index);
                hash.u8(u8::from(marker.active));
            } else {
                hash.u8(0);
            }
            hash.u8(u8::from(self.player_action0_prepared_for_flight));
        }
        if !self.death_bursts.is_empty() {
            hash.bytes(b"death-bursts\0");
            hash.u32(u32::try_from(self.death_bursts.len()).expect("death burst count fits u32"));
            for burst in &self.death_bursts {
                hash.u16(burst.source_entity_index);
                hash.u16(burst.parent_entity_index);
                hash.u16(burst.position.x);
                hash.u16(burst.position.y);
                hash.u16(burst.position.z.cast_unsigned());
                hash.u32(burst.max_life.cast_unsigned());
                hash.u16(burst.life_ticks.cast_unsigned());
                hash.u16(burst.subspell_index);
                hash.u32(burst.control_flags);
                hash.u8(u8::from(burst.active));
            }
        }
        hash.u32(
            u32::try_from(self.house_completion_constructions.len())
                .expect("house completion construction count fits u32"),
        );
        for construction in &self.house_completion_constructions {
            hash.u32(construction.id);
            hash.u16(construction.source_entity_index);
            hash.u16(construction.parent_entity_index);
            hash.u16(construction.owner_entity_index);
            hash.u16(construction.position.x);
            hash.u16(construction.position.y);
            hash.u16(construction.position.z.cast_unsigned());
            hash.u8(construction.stage);
            hash.u16(construction.collision_half_width.cast_unsigned());
            hash.u16(construction.collision_half_depth.cast_unsigned());
            hash.u32(construction.max_life.cast_unsigned());
            hash.u32(construction.life.cast_unsigned());
            hash.u32(construction.control_flags);
            hash.u8(construction.constructor_latch);
            hash.u16(construction.yaw.cast_unsigned());
            hash.u16(construction.fov.cast_unsigned());
            hash.u16(construction.timer.cast_unsigned());
            hash.u8(u8::from(construction.initialized));
            hash.u8(u8::from(construction.active));
        }
        hash.u32(
            u32::try_from(self.house_construction_effects.len())
                .expect("house construction effect count fits u32"),
        );
        for effect in &self.house_construction_effects {
            match *effect {
                HouseConstructionSourceEffect::DrawingDisabled {
                    house_entity_index,
                    tile,
                    source_entity_index,
                } => {
                    hash.u8(1);
                    hash.u16(house_entity_index);
                    hash.u16(tile);
                    hash.u16(source_entity_index);
                }
                HouseConstructionSourceEffect::ActorKilledAndLinked {
                    house_entity_index,
                    house_source_id,
                    tile,
                    source_entity_index,
                } => {
                    hash.u8(2);
                    hash.u16(house_entity_index);
                    hash.u16(house_source_id);
                    hash.u16(tile);
                    hash.u16(source_entity_index);
                }
                HouseConstructionSourceEffect::ConstructionAllocated {
                    house_entity_index,
                    parent_entity_index,
                    source_entity_index,
                    building_index,
                } => {
                    hash.u8(3);
                    hash.u16(house_entity_index);
                    hash.u16(parent_entity_index);
                    hash.u16(source_entity_index);
                    hash.u8(building_index);
                }
                HouseConstructionSourceEffect::ConstructionAllocationFailed {
                    house_entity_index,
                    parent_entity_index,
                    building_index,
                } => {
                    hash.u8(4);
                    hash.u16(house_entity_index);
                    hash.u16(parent_entity_index);
                    hash.u8(building_index);
                }
            }
        }
        hash.u32(self.global_rng);
        hash.u32(self.next_effect_id);
        hash.bytes(&self.model_phase_counters);
        hash.finish()
    }

    /// Exact versioned digest for the mutable state that controls action 51's
    /// NewEvent fallback path.
    ///
    /// This domain intentionally excludes `house_construction_effects`: that
    /// vector is an explanatory receipt, not remc2 state. It includes the
    /// complete bounded allocator, all raw parent/child fields, every mutable
    /// seeker head and `next_0`, both directions of map membership, and the
    /// live model-42 construction projection.
    #[must_use]
    pub fn action_51_fallback_state_hash_v1(&self) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-action-51-fallback-state-v1\0");

        hash.u32(u32::try_from(self.arena.slots.len()).expect("source arena size fits u32"));
        for (index, record) in self.arena.slots.iter().copied().enumerate() {
            hash.u16(u16::try_from(index).expect("source arena index fits u16"));
            hash.u16(record.index);
            hash.u8(u8::from(record.active));
            hash.u8(record.class);
            hash.u8(record.model);
            hash.u8(record.action);
            hash.u8(record.phase);
            hash.u16(record.entity_rng);
            hash.u32(record.control_flags);
            hash.source_occupant(self.arena.pool.occupants[index]);
            hash.u8(u8::from(self.arena.pool.disabled[index]));
            hash.u8(u8::from(self.arena.pool.replaceable[index]));
            hash.u16(self.arena.ids[index]);
            hash.u32(self.arena.lives[index].cast_unsigned());
            hash.u16(self.arena.building_indices[index].cast_unsigned());
            hash.u16(self.arena.axes[index].x);
            hash.u16(self.arena.axes[index].y);
            hash.u16(self.arena.axes[index].z.cast_unsigned());
            hash.u16(self.arena.house_links[index][0]);
            hash.u16(self.arena.house_links[index][1]);
            hash.u16(self.arena.class_3_action_states[index].cast_unsigned());
        }

        hash.u32(
            u32::try_from(self.arena.pool.free_stack.len()).expect("free stack length fits u32"),
        );
        for slot in &self.arena.pool.free_stack {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.arena.pool.replaceable_stack.len())
                .expect("replaceable stack length fits u32"),
        );
        for slot in &self.arena.pool.replaceable_stack {
            hash.u16(*slot);
        }
        hash.u32(self.arena.pool.raw_replaceable_cursor.cast_unsigned());
        hash.u32(self.arena.pool.fallback_allocation_count);
        hash.u32(self.source_turn_fallback_allocation_count);
        hash.u32(
            u32::try_from(self.arena.pool.replaced_imported_slots.len())
                .expect("replacement queue length fits u32"),
        );
        for slot in &self.arena.pool.replaced_imported_slots {
            hash.u16(*slot);
        }
        hash.u32(
            u32::try_from(self.arena.pool.replaced_authored_slots.len())
                .expect("authored replacement queue length fits u32"),
        );
        for (slot, authored_index) in &self.arena.pool.replaced_authored_slots {
            hash.u16(*slot);
            hash.u16(*authored_index);
        }

        for head in self.arena.targeting.all_heads() {
            hash.u16(head);
        }
        hash.u32(
            u32::try_from(self.arena.targeting.next.len()).expect("targeting link extent fits u32"),
        );
        for next in self.arena.targeting.next.iter() {
            hash.u16(*next);
        }
        hash.u8(u8::from(self.targeting_imported_lists_sampled));
        hash.bytes(&self.arena.map_chains.raw_topology_bytes_v1());

        hash.u32(
            u32::try_from(self.house_completion_constructions.len())
                .expect("construction count fits u32"),
        );
        for construction in &self.house_completion_constructions {
            hash.u32(construction.id);
            hash.u16(construction.source_entity_index);
            hash.u16(construction.parent_entity_index);
            hash.u16(construction.owner_entity_index);
            hash.u16(construction.position.x);
            hash.u16(construction.position.y);
            hash.u16(construction.position.z.cast_unsigned());
            hash.u8(construction.stage);
            hash.u16(construction.collision_half_width.cast_unsigned());
            hash.u16(construction.collision_half_depth.cast_unsigned());
            hash.u32(construction.max_life.cast_unsigned());
            hash.u32(construction.life.cast_unsigned());
            hash.u32(construction.control_flags);
            hash.u8(construction.constructor_latch);
            hash.u16(construction.yaw.cast_unsigned());
            hash.u16(construction.fov.cast_unsigned());
            hash.u16(construction.timer.cast_unsigned());
            hash.u8(u8::from(construction.initialized));
            hash.u8(u8::from(construction.active));
        }
        hash.u32(self.next_effect_id);
        hash.u32(self.global_rng);
        hash.finish()
    }

    /// Compose the established source-arena digest with the complete fixed
    /// dynamic-light array under an explicit new domain.
    #[must_use]
    pub fn source_arena_hash_v2(&self) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-source-arena-v2\0");
        hash.u64(self.source_arena_hash_v1());
        hash.u64(self.dynamic_lighting.hash_v1());
        hash.finish()
    }

    /// Versioned complete hash for the reachable player dying/banished slice.
    ///
    /// The source-arena v1 digest remains its established allocation domain.
    /// This v2 domain composes it with every future-driving flight/context
    /// field plus the source-turn palette phase used by actions 2 and 3.
    #[must_use]
    pub fn player_lifecycle_hash_v2(&self, player: &FlightState, context: &FlightContext) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-player-lifecycle-v2\0");
        hash.u64(self.source_arena_hash_v1());
        hash.u64(crate::state_hash(player));
        hash.u64(crate::conformance_hash_v2(player, context));
        hash.u32(self.source_turn_counter);
        hash.u8(u8::from(self.source_color_phase_6));
        hash.finish()
    }
}
