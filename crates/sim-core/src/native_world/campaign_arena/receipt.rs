//! Deterministic arena state receipts.
use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    pub fn reset_hash(&self) -> String {
        self.reset_hash_inner(None)
    }

    #[must_use]
    pub(crate) fn reset_hash_with_terrain(&self, terrain: &SessionTerrain) -> String {
        self.reset_hash_with_terrain_hash(terrain.deterministic_hash())
    }

    pub(crate) fn reset_hash_with_terrain_hash(&self, terrain_hash: u64) -> String {
        self.reset_hash_inner(Some(terrain_hash))
    }

    fn reset_hash_inner(&self, terrain_hash: Option<u64>) -> String {
        let mut hasher = Sha256::new();
        hasher.update(REMC2_SPEC_COMMIT.as_bytes());
        if let Some(terrain_hash) = terrain_hash {
            hasher.update(terrain_hash.to_le_bytes());
        }
        hasher.update(self.global_rng.to_le_bytes());
        hasher.update(self.sentinel_rng.to_le_bytes());
        hasher.update(self.player_mana.to_le_bytes());
        hasher.update(self.player_castle_entity_index.to_le_bytes());
        hasher.update([self.player_castle_stage, self.player_castle_aux_flags]);
        hasher.update([self.player_model, self.player_terrain_flags]);
        hasher.update(self.player_spell_slot_2.to_le_bytes());
        hasher.update(self.player_spell_holder_action.to_le_bytes());
        hasher.update(self.player_spell_holder_max_action.to_le_bytes());
        for coefficient in self.castle_stage_coefficients {
            hasher.update(coefficient.to_le_bytes());
        }
        hasher.update(self.castle_controller_coefficients);
        hasher.update((self.castle_owner_stage_coefficients.len() as u64).to_le_bytes());
        for (&(owner, generation), coefficients) in &self.castle_owner_stage_coefficients {
            hasher.update(owner.to_le_bytes());
            hasher.update(generation.to_le_bytes());
            for coefficient in coefficients {
                hasher.update(coefficient.to_le_bytes());
            }
        }
        hasher.update((self.castle_owner_controller_coefficients.len() as u64).to_le_bytes());
        for (&(owner, generation), coefficients) in &self.castle_owner_controller_coefficients {
            hasher.update(owner.to_le_bytes());
            hasher.update(generation.to_le_bytes());
            hasher.update(coefficients);
        }
        for slot in &self.slots.free_slots {
            hasher.update(slot.to_le_bytes());
        }
        for slot in &self.replacement_cursor_exclusions {
            hasher.update(slot.to_le_bytes());
        }
        hasher.update(b"replacement-list-epoch-v1");
        hasher.update(self.replacement_list_epoch.to_le_bytes());
        for (slot, rng) in &self.slots.values {
            hasher.update(slot.to_le_bytes());
            hasher.update(rng.to_le_bytes());
        }
        for (slot, rng) in &self.source_rng {
            hasher.update(slot.to_le_bytes());
            hasher.update(rng.to_le_bytes());
        }
        hasher.update(b"source-phase-sidecars-v1");
        for (slot, phase) in &self.source_phase_sidecars {
            hasher.update(slot.to_le_bytes());
            hasher.update([*phase]);
        }
        for (slot, owner) in &self.source_owner {
            hasher.update(slot.to_le_bytes());
            hasher.update(owner.to_le_bytes());
        }
        if !self.converted_skeleton_origins.is_empty() {
            hasher.update(b"converted-skeleton-origins-v1");
            hasher.update((self.converted_skeleton_origins.len() as u32).to_le_bytes());
            for (slot, producer) in &self.converted_skeleton_origins {
                hasher.update(slot.to_le_bytes());
                hasher.update(producer.to_le_bytes());
            }
        }
        hasher.update(b"authored-house-record-by-source-v1");
        for (slot, authored_record) in &self.authored_house_record_by_source {
            hasher.update(slot.to_le_bytes());
            hasher.update(authored_record.to_le_bytes());
        }
        for (owner, class) in &self.owner_class {
            hasher.update(owner.to_le_bytes());
            hasher.update([*class]);
        }
        for (owner, max_mana) in &self.owner_max_mana {
            hasher.update(owner.to_le_bytes());
            hasher.update(max_mana.to_le_bytes());
        }
        hasher.update(b"source-owner-base-max-mana-v1");
        for (owner, base) in &self.owner_base_max_mana {
            hasher.update(owner.to_le_bytes());
            hasher.update(base.to_le_bytes());
        }
        for row in &self.owner_mana_rows {
            hasher.update(row.source_entity_index.to_le_bytes());
            hasher.update([row.source_class, row.source_model]);
            hasher.update(row.player_entity_index.to_le_bytes());
            hasher.update(row.mana.to_le_bytes());
            hasher.update([u8::from(row.active)]);
        }
        for (owner, mana) in &self.owner_mana_aggregate {
            hasher.update(owner.to_le_bytes());
            hasher.update(mana.to_le_bytes());
        }
        hasher.update(self.owner_mana_global.to_le_bytes());
        for sphere in &self.spheres {
            hasher.update(sphere.id.to_le_bytes());
            hasher.update(sphere.source_entity_index.to_le_bytes());
            if sphere.action != 41 {
                hasher.update(b"mana-sphere-current-action-v1");
                hasher.update([sphere.action]);
            }
            hasher.update(sphere.entity_rng.to_le_bytes());
            hasher.update(sphere.position.x.to_le_bytes());
            hasher.update(sphere.position.y.to_le_bytes());
            hasher.update(sphere.position.z.to_le_bytes());
            hasher.update(sphere.velocity_x.to_le_bytes());
            hasher.update(sphere.velocity_y.to_le_bytes());
            hasher.update(sphere.vertical_velocity.to_le_bytes());
            hasher.update(sphere.yaw.to_le_bytes());
            hasher.update(sphere.roll.to_le_bytes());
            hasher.update(sphere.actual_speed.to_le_bytes());
            hasher.update(sphere.max_life.to_le_bytes());
            hasher.update(sphere.life.to_le_bytes());
            hasher.update(sphere.mana.to_le_bytes());
            hasher.update(sphere.particle_index.to_le_bytes());
            hasher.update(sphere.collision_yaw.to_le_bytes());
            hasher.update(sphere.collision_pitch.to_le_bytes());
            hasher.update(sphere.collision_roll.to_le_bytes());
            hasher.update(sphere.collision_fov.to_le_bytes());
            hasher.update(sphere.owner_entity_index.to_le_bytes());
            hasher.update(sphere.player_entity_index.to_le_bytes());
            hasher.update(sphere.incoming_owner_entity_index.to_le_bytes());
            hasher.update(sphere.incoming_possession_payload.to_le_bytes());
            if sphere.ordinary_damage_payload != 0 || sphere.ordinary_damage_owner != 0 {
                hasher.update(b"mana-sphere-ordinary-mailbox-v1");
                hasher.update(sphere.ordinary_damage_payload.to_le_bytes());
                hasher.update(sphere.ordinary_damage_owner.to_le_bytes());
            }
            hasher.update(sphere.attraction_source_entity_index.to_le_bytes());
            hasher.update(sphere.attraction_step.to_le_bytes());
            hasher.update(sphere.attraction_distance_high.to_le_bytes());
            hasher.update(sphere.assigned_carrier_id.to_le_bytes());
            hasher.update(sphere.assigned_defender_slot.to_le_bytes());
            hasher.update(sphere.control_flags.to_le_bytes());
            hasher.update([sphere.phase]);
            hasher.update([u8::from(sphere.active), u8::from(sphere.pending_delete)]);
        }
        for burst in &self.death_bursts {
            hasher.update(burst.source_entity_index.to_le_bytes());
            hasher.update(burst.entity_rng.to_le_bytes());
            hasher.update(burst.parent_entity_index.to_le_bytes());
            hasher.update(burst.id_entity_index.to_le_bytes());
            hasher.update(burst.position.x.to_le_bytes());
            hasher.update(burst.position.y.to_le_bytes());
            hasher.update(burst.position.z.to_le_bytes());
            hasher.update(burst.max_life.to_le_bytes());
            hasher.update(burst.life_ticks.to_le_bytes());
            hasher.update(burst.subspell_index.to_le_bytes());
            hasher.update(burst.control_flags.to_le_bytes());
            hasher.update([burst.source_byte_3e, u8::from(burst.active)]);
        }
        hasher.update(b"player-death-markers-v1");
        for marker in &self.player_death_markers {
            hasher.update(marker.source_entity_index.to_le_bytes());
            hasher.update(marker.entity_rng.to_le_bytes());
            hasher.update(marker.trigger_player_entity_index.to_le_bytes());
            if marker.pending_damage != 0 || marker.pending_attacker_entity_index != 0 {
                hasher.update(b"player-death-marker-contact-v1");
                hasher.update(marker.pending_damage.to_le_bytes());
                hasher.update(marker.pending_attacker_entity_index.to_le_bytes());
            }
            if marker.player_entity_index != 0
                || marker.pending_possession_owner != 0
                || marker.pending_possession_payload != 0
            {
                hasher.update(b"player-death-marker-possession-v1");
                hasher.update(marker.player_entity_index.to_le_bytes());
                hasher.update(marker.pending_possession_owner.to_le_bytes());
                hasher.update(marker.pending_possession_payload.to_le_bytes());
            }
            hasher.update(marker.position.x.to_le_bytes());
            hasher.update(marker.position.y.to_le_bytes());
            hasher.update(marker.position.z.to_le_bytes());
            hasher.update([marker.dispatch_phase]);
            hasher.update(marker.constructor_phase.to_le_bytes());
            hasher.update([marker.byte_38]);
            hasher.update(marker.max_life.to_le_bytes());
            hasher.update(marker.life.to_le_bytes());
            hasher.update(marker.particle_parameter_index.to_le_bytes());
            hasher.update([u8::from(marker.active)]);
            if marker.control_flags != 12 {
                hasher.update(b"player-death-marker-control-flags-v1");
                hasher.update(marker.control_flags.to_le_bytes());
            }
        }
        for replacement in &self.spell_replacements {
            hasher.update(replacement.source_entity_index.to_le_bytes());
            hasher.update(replacement.entity_rng.to_le_bytes());
            hasher.update(replacement.parent_entity_index.to_le_bytes());
            hasher.update(replacement.position.x.to_le_bytes());
            hasher.update(replacement.position.y.to_le_bytes());
            hasher.update(replacement.position.z.to_le_bytes());
            hasher.update([replacement.family, replacement.action, replacement.phase]);
            hasher.update(replacement.control_flags.to_le_bytes());
            hasher.update([u8::from(replacement.active)]);
        }
        for source in &self.spell_pickups {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.family, source.action, source.phase]);
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.active)]);
        }
        hasher.update(b"speed-trails-v1");
        for trail in &self.speed_trails {
            hasher.update(trail.source_entity_index.to_le_bytes());
            hasher.update(trail.entity_rng.to_le_bytes());
            hasher.update(trail.source_id.to_le_bytes());
            hasher.update([trail.class, trail.model, trail.action]);
            hasher.update(trail.position.x.to_le_bytes());
            hasher.update(trail.position.y.to_le_bytes());
            hasher.update(trail.position.z.to_le_bytes());
            hasher.update([trail.phase]);
            hasher.update(trail.max_life.to_le_bytes());
            hasher.update(trail.life.to_le_bytes());
            hasher.update(trail.control_flags.to_le_bytes());
            hasher.update([u8::from(trail.active)]);
        }
        hasher.update(b"terrain-strip-close-triggers-v1");
        for source in &self.terrain_strip_close_triggers {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.class,
                source.model,
                source.action,
                source.source_byte_3e,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        hasher.update(b"authored-model1-v1");
        for source in &self.authored_model1 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.model, source.action, source.phase]);
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.last_sound_id.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.drawing_enabled), u8::from(source.active)]);
        }
        for source in &self.authored_model45 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update(source.target_group.to_le_bytes());
            hasher.update(source.parameter_1.to_le_bytes());
            hasher.update([source.source_class, source.model, source.action]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.minimum_speed.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update([source.font_type_index, source.source_byte_38]);
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.mana.to_le_bytes());
            hasher.update(source.max_mana.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update([source.particle_byte_0x5d]);
            hasher.update(source.view_pitch.to_le_bytes());
            hasher.update(source.view_yaw.to_le_bytes());
            hasher.update(source.view_fov.to_le_bytes());
            hasher.update(source.view_roll.to_le_bytes());
            hasher.update(source.axis_x.to_le_bytes());
            hasher.update(source.axis_z.to_le_bytes());
            hasher.update(source.byte_0x46.to_le_bytes());
            hasher.update(source.parent_entity_index.to_le_bytes());
            hasher.update([source.source_byte_3e]);
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.drawing_enabled), u8::from(source.active)]);
        }
        for source in &self.authored_model13 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.source_class, source.model, source.action]);
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
        }
        for source in &self.bee_creatures {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            match source.origin {
                BeeCreatureOrigin::InitialPackage => {
                    hasher.update(b"initial-package-bee-origin-v1");
                }
                BeeCreatureOrigin::AuthoredRecord { authored_index } => {
                    // Preserve the established authored-Bee hash stream
                    // byte-for-byte; spell-created origins carry markers.
                    hasher.update(authored_index.to_le_bytes());
                }
                BeeCreatureOrigin::MorphSpell { holder_slot } => {
                    hasher.update(b"morph-bee-origin-v1");
                    hasher.update(holder_slot.to_le_bytes());
                }
                BeeCreatureOrigin::SummonedSpell { holder_slot } => {
                    hasher.update(b"summoned-spell-bee-origin-v1");
                    hasher.update(holder_slot.to_le_bytes());
                }
                BeeCreatureOrigin::HostedPlacement { ordinal } => {
                    hasher.update(b"hosted-bee-origin-v1");
                    hasher.update(ordinal.to_le_bytes());
                }
                BeeCreatureOrigin::DebugSpawn => hasher.update(b"debug-spawn-bee-origin-v1"),
            }
            hasher.update(source.parent_entity_index.to_le_bytes());
            source.hash_owned_relations(&mut hasher);
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.phase,
                source.source_byte_3e,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.minimum_speed.to_le_bytes());
            hasher.update(source.maximum_speed.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.mana.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.pending_damage.to_le_bytes());
            hasher.update(source.pending_attacker_entity_index.to_le_bytes());
            hasher.update(source.damage_attacker_entity_index.to_le_bytes());
            hasher.update(source.kill_credit_entity_index.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.target_entity_index.unwrap_or(u16::MAX).to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.pitch.to_le_bytes());
            hasher.update(source.roll.to_le_bytes());
            hasher.update(source.source_byte_39.to_le_bytes());
            hasher.update([source.stage_var1, source.stage_var2]);
            match source.stage_target {
                Some(target) => {
                    hasher.update([1]);
                    hasher.update(target.x.to_le_bytes());
                    hasher.update(target.y.to_le_bytes());
                    hasher.update(target.z.to_le_bytes());
                }
                None => hasher.update([0]),
            }
            hasher.update(source.vertical_step.to_le_bytes());
            hasher.update(source.action_window.to_le_bytes());
            hasher.update(source.last_sound_id.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
        }
        hasher.update(b"level2-bee-model2-constructor-phase-v1");
        hasher.update([self.bee_model2_constructor_phase]);
        hasher.update(b"level2-authored-bee-kill-census-v1");
        for (killer_entity_index, count) in &self.authored_bee_kill_census {
            hasher.update(killer_entity_index.to_le_bytes());
            hasher.update(count.to_le_bytes());
        }
        hasher.update(b"level2-authored-bee-deferred-reclaim-v1");
        for source_entity_index in &self.deferred_bee_reclaims {
            hasher.update(source_entity_index.to_le_bytes());
        }
        hasher.update(b"level2-authored-switch-producer-v1");
        for source in &self.authored_switch_producers {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.phase,
                source.cooldown,
                u8::from(source.fired),
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.stage_tag.to_le_bytes());
            hasher.update(source.word_10.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        hasher.update(b"level2-authored-tree-v1");
        for source in &self.authored_trees {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.source_byte_38,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.owner_entity_index.to_le_bytes());
            hasher.update(source.pending_damage.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.pitch.to_le_bytes());
            hasher.update(source.roll.to_le_bytes());
            hasher.update(source.fov.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update(source.last_sphere_source_entity_index.to_le_bytes());
            hasher.update(source.last_sphere_word_0x2c.to_le_bytes());
            hasher.update(source.last_sphere_position_z.to_le_bytes());
        }
        hasher.update(b"level2-authored-model32-v1");
        for source in &self.authored_model32 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.objective_stage_index,
                source.source_byte_3e,
                u8::from(source.fired),
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.stage_tag.to_le_bytes());
            hasher.update(source.word_10.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        hasher.update(b"level2-authored-model59-v1");
        for source in &self.authored_model59 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.source_byte_3e,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        if !self.model59_smoke_children.is_empty() {
            hasher.update(b"level2-model59-smoke-child-v1");
            for child in &self.model59_smoke_children {
                hasher.update(child.source_entity_index.to_le_bytes());
                if child.source_word_30 != 0
                    || child.pending_damage != 0
                    || child.pending_attacker_entity_index != 0
                {
                    hasher.update(b"smoke13-wind-mailbox-v1");
                    hasher.update(child.source_word_30.to_le_bytes());
                    hasher.update(child.pending_damage.to_le_bytes());
                    hasher.update(child.pending_attacker_entity_index.to_le_bytes());
                }
                hasher.update(child.entity_rng.to_le_bytes());
                hasher.update([
                    child.source_class,
                    child.model,
                    child.action,
                    child.phase,
                    u8::from(child.drawing_enabled),
                    u8::from(child.active),
                ]);
                hasher.update(child.max_life.to_le_bytes());
                hasher.update(child.life.to_le_bytes());
                hasher.update(child.max_speed.to_le_bytes());
                hasher.update(child.actual_speed.to_le_bytes());
                hasher.update(child.dword_0x10.to_le_bytes());
                hasher.update(child.particle_index.to_le_bytes());
                hasher.update(child.yaw.to_le_bytes());
                hasher.update(child.control_flags.to_le_bytes());
                hasher.update(child.position.x.to_le_bytes());
                hasher.update(child.position.y.to_le_bytes());
                hasher.update(child.position.z.to_le_bytes());
            }
        }
        hasher.update(b"level2-authored-model53-v2");
        if !self.authored_model53.is_empty() {
            // Empty families keep the existing campaign hash bytes. Only
            // actual model53 records use the corrected source-width fields.
            hasher.update(b"source-life-i32-v3");
        }
        for source in &self.authored_model53 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.source_yaw.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update([source.source_byte_39 as u8]);
            hasher.update([
                source.byte_0x43,
                source.byte_0x44,
                source.byte_0x46,
                u8::from(source.water_spawn_requested),
            ]);
            hasher.update(source.word_0x2c.to_le_bytes());
            hasher.update(source.sprite_index.to_le_bytes());
            hasher.update(source.last_sound_id.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        hasher.update(b"level2-authored-model5-water-splash-v1");
        for source in &self.authored_model5_water_splashes {
            if source.animation_limit.is_some() || source.actual_speed != 0 || source.collision_axes.is_some() {
                hasher.update(b"water-splash-current-callback-fields-v1");
                hasher.update([
                    u8::from(source.animation_limit.is_some()),
                    source.animation_limit.unwrap_or(0),
                    source.animation_frame,
                ]);
                hasher.update(source.actual_speed.to_le_bytes());
                if let Some(axes) = source.collision_axes {
                    hasher.update([1]);
                    for value in axes { hasher.update(value.to_le_bytes()); }
                } else { hasher.update([0]); }
            }
            if source.animation_frame != 0 {
                hasher.update(b"ash-frame-v1");
                hasher.update([source.animation_frame]);
            }
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update([
                source.source_class,
                source.model,
                source.action,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.sprite_index.to_le_bytes());
            hasher.update(source.last_sound_id.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        for child in &self.model13_spawned_children {
            hasher.update(child.source_entity_index.to_le_bytes());
            if child.source_word_30 != 0
                || child.pending_damage != 0
                || child.pending_attacker_entity_index != 0
            {
                hasher.update(b"smoke14-wind-mailbox-v1");
                hasher.update(child.source_word_30.to_le_bytes());
                hasher.update(child.pending_damage.to_le_bytes());
                hasher.update(child.pending_attacker_entity_index.to_le_bytes());
            }
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update([child.source_class, child.model, child.action]);
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.max_speed.to_le_bytes());
            hasher.update(child.actual_speed.to_le_bytes());
            hasher.update(child.dword_0x10.to_le_bytes());
            hasher.update(child.particle_index.to_le_bytes());
            hasher.update(child.entity_index.to_le_bytes());
            hasher.update([child.subtype]);
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([
                child.phase,
                u8::from(child.drawing_enabled),
                u8::from(child.active),
            ]);
        }
        for source in &self.authored_model6 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.model, source.action]);
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.height_offset.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.phase.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.active)]);
        }
        for child in &self.model6_spawned_children {
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update([child.source_class, child.model, child.action]);
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.actual_speed.to_le_bytes());
            hasher.update(child.min_speed.to_le_bytes());
            hasher.update(child.max_speed.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.height_offset.to_le_bytes());
            hasher.update(child.dword_0x10.to_le_bytes());
            hasher.update(child.particle_index.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([u8::from(child.active)]);
        }
        for source in &self.authored_model17 {
            if source.pitch != 0 || source.target_source_entity_index != 0 || source.source_byte_46 != 0 {
                hasher.update(b"model17-impact-payload-v1");
                hasher.update(source.pitch.to_le_bytes());
                hasher.update(source.target_source_entity_index.to_le_bytes());
                hasher.update([source.source_byte_46]);
            }
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.source_class, source.model, source.action]);
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.phase.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.active)]);
        }
        for child in &self.model17_spawned_children {
            if child.animation_frame != 0 {
                hasher.update(b"impact-frame-v1");
                hasher.update([child.animation_frame]);
            }
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update([child.source_class, child.model, child.action]);
            hasher.update(child.subspell_index.to_le_bytes());
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.dword_0x10.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update(child.shift_rot_x.to_le_bytes());
            hasher.update(child.shift_rot_y.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.pitch.to_le_bytes());
            hasher.update(child.source_word_2c.to_le_bytes());
            hasher.update(child.target_source_entity_index.to_le_bytes());
            hasher.update(child.phase.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([u8::from(child.active)]);
        }
        for source in &self.fields.authored_model22 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.source_class, source.model, source.action]);
            if source.pending_damage != 0 || source.pending_attacker_entity_index != 0 {
                hasher.update(b"wind-contact-v1");
                hasher.update(source.pending_damage.to_le_bytes());
                hasher.update(source.pending_attacker_entity_index.to_le_bytes());
            }
            hasher.update(source.word_0x2c.to_le_bytes());
            hasher.update(source.word_0x2e.to_le_bytes());
            hasher.update([source.byte_0x38]);
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.minimum_speed.to_le_bytes());
            hasher.update(source.maximum_speed.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.control_flags.to_le_bytes());
            hasher.update(source.word_0x30.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.pitch.to_le_bytes());
            hasher.update(source.roll.to_le_bytes());
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.axis_position.x.to_le_bytes());
            hasher.update(source.axis_position.y.to_le_bytes());
            hasher.update(source.axis_position.z.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([source.phase, u8::from(source.active)]);
        }
        for child in &self.fields.model22_spawned_children {
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_id.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update([child.source_class, child.model, child.action]);
            hasher.update([child.segment_index]);
            hasher.update(child.word_0x2c.to_le_bytes());
            hasher.update(child.word_0x36.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.pitch.to_le_bytes());
            hasher.update(child.roll.to_le_bytes());
            hasher.update(child.particle_index.to_le_bytes());
            hasher.update(child.shift_rot_x.to_le_bytes());
            hasher.update(child.shift_rot_y.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([
                child.phase,
                u8::from(child.drawing_enabled),
                u8::from(child.active),
            ]);
        }
        for source in &self.authored_model76 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_id.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.source_class, source.model, source.action]);
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.minimum_speed.to_le_bytes());
            hasher.update(source.maximum_speed.to_le_bytes());
            hasher.update(source.word_0x2c.to_le_bytes());
            hasher.update(source.font_type_index.to_le_bytes());
            hasher.update([source.state]);
            hasher.update(source.target_entity_index.to_le_bytes());
            hasher.update(source.target_position.x.to_le_bytes());
            hasher.update(source.target_position.y.to_le_bytes());
            hasher.update(source.target_position.z.to_le_bytes());
            hasher.update(source.target_pitch.to_le_bytes());
            hasher.update(source.target_height_offset.to_le_bytes());
            hasher.update(source.target_control_flags.to_le_bytes());
            hasher.update(source.target_life.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.pitch.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
        }
        for child in &self.model76_children {
            if child.visual_index != 340 {
                hasher.update(b"fire-sphere-selector-v1");
                hasher.update(child.visual_index.to_le_bytes());
            }
            if child.pending_damage != 0 || child.pending_damage_owner != 0 {
                hasher.update(b"fire-sphere-damage-v1");
                hasher.update(child.pending_damage.to_le_bytes());
                hasher.update(child.pending_damage_owner.to_le_bytes());
            }
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_id.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update([child.source_class, child.model, child.action]);
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.subspell_index.to_le_bytes());
            hasher.update(child.actual_speed.to_le_bytes());
            hasher.update(child.minimum_speed.to_le_bytes());
            hasher.update(child.maximum_speed.to_le_bytes());
            hasher.update(child.word_0x2c.to_le_bytes());
            hasher.update([child.row_index, child.column_index, child.chain_index]);
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.pitch.to_le_bytes());
            hasher.update(child.roll.to_le_bytes());
            hasher.update(child.fov.to_le_bytes());
            hasher.update(child.collision_yaw.to_le_bytes());
            hasher.update(child.collision_pitch.to_le_bytes());
            hasher.update(child.collision_roll.to_le_bytes());
            hasher.update(child.collision_fov.to_le_bytes());
            hasher.update(child.shift_rot_x.to_le_bytes());
            hasher.update(child.shift_rot_y.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([
                child.phase,
                u8::from(child.drawing_enabled),
                u8::from(child.active),
            ]);
        }
        for tail in &self.model76_tail_spawns {
            hasher.update(tail.source_entity_index.to_le_bytes());
            hasher.update(tail.entity_rng.to_le_bytes());
            hasher.update(tail.parent_entity_index.to_le_bytes());
            hasher.update(tail.parent_entity_id.to_le_bytes());
            hasher.update([tail.source_class, tail.model, tail.action]);
            hasher.update(tail.subspell_index.to_le_bytes());
            hasher.update(tail.max_life.to_le_bytes());
            hasher.update(tail.life.to_le_bytes());
            hasher.update(tail.shift_rot_x.to_le_bytes());
            hasher.update(tail.shift_rot_y.to_le_bytes());
            hasher.update(tail.particle_index.to_le_bytes());
            hasher.update(tail.position.x.to_le_bytes());
            hasher.update(tail.position.y.to_le_bytes());
            hasher.update(tail.position.z.to_le_bytes());
            hasher.update([tail.phase]);
            hasher.update(tail.control_flags.to_le_bytes());
            hasher.update([u8::from(tail.active)]);
        }
        hasher.update(b"authored-class14-v2");
        hasher.update(self.class14_model3_handle.to_le_bytes());
        hasher.update(self.class14_model4_handle.to_le_bytes());
        hasher.update([u8::from(self.activation_settings.secret_entry_suppressed)]);
        for source in &self.authored_class14 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([source.model, source.action]);
            match source.experience_award {
                Some(award) => {
                    hasher.update([1]);
                    hasher.update(award.to_le_bytes());
                }
                None => hasher.update([0]),
            }
            hasher.update(source.particle.to_le_bytes());
            hasher.update([source.control_flags]);
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.activation_group.to_le_bytes());
            hasher.update(source.stage_tag.to_le_bytes());
            hasher.update(source.phase.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
            hasher.update([u8::from(source.drawing_enabled)]);
            hasher.update([u8::from(source.active)]);
        }
        hasher.update(b"authored-class5-v5");
        hasher.update(self.source_creature_population.to_le_bytes());
        hasher.update([
            self.class5_model0_constructor_phase,
            self.class5_model1_constructor_phase,
            self.class5_model3_constructor_phase,
            self.class5_model4_constructor_phase,
            self.class5_model9_constructor_phase,
            self.class5_model14_constructor_phase,
            self.class5_model19_constructor_phase,
        ]);
        hasher.update(b"castle-auxiliary-constructor-phase-v1");
        if self.morph.phases != [0; 2] {
            hasher.update(b"morph-body-constructor-phases-v1");
            hasher.update(self.morph.phases);
        }
        if !self.morph.bodies.is_empty() {
            hasher.update(b"morph-holder-bodies-v1");
            for (holder, (holder_generation, body)) in &self.morph.bodies {
                hasher.update(holder.to_le_bytes());
                hasher.update(holder_generation.to_le_bytes());
                hasher.update(body.source_slot.to_le_bytes());
                hasher.update(body.generation.to_le_bytes());
            }
        }
        hasher.update([self.castle_auxiliary_constructor_phase]);
        for source in &self.authored_class5 {
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.authored_index.to_le_bytes());
            hasher.update([
                source.model,
                source.action,
                source.source_byte_3e,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.minimum_speed.to_le_bytes());
            hasher.update(source.maximum_speed.to_le_bytes());
            hasher.update(source.actual_speed.to_le_bytes());
            hasher.update(source.max_life.to_le_bytes());
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.mana.to_le_bytes());
            hasher.update(source.max_mana.to_le_bytes());
            hasher.update(source.subspell_index.to_le_bytes());
            hasher.update(source.dword_0x10.to_le_bytes());
            hasher.update(source.pending_word_0x62.to_le_bytes());
            hasher.update(source.word_0x26.to_le_bytes());
            hasher.update(source.word_0x24.to_le_bytes());
            hasher.update([source.byte_0x3b]);
            hasher.update(source.word_0x96_150.to_le_bytes());
            hasher.update([source.byte_0x46_70]);
            hasher.update(source.particle_index.to_le_bytes());
            hasher.update(source.source_byte_39.to_le_bytes());
            hasher.update(source.yaw.to_le_bytes());
            hasher.update(source.pitch.to_le_bytes());
            hasher.update(source.roll.to_le_bytes());
            hasher.update(source.fov.to_le_bytes());
            hasher.update(source.shift_rot_x.to_le_bytes());
            hasher.update(source.shift_rot_y.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        hasher.update(b"authored-firefly-stage-v1");
        for state in &self.authored_fireflies {
            hasher.update(state.source_entity_index.to_le_bytes());
            if state.entity_id != state.source_entity_index {
                hasher.update(b"firefly-source-id-v1");
                hasher.update(state.entity_id.to_le_bytes());
            }
            hasher.update(state.linked_entity_index.to_le_bytes());
            hasher.update(state.control_flags.to_le_bytes());
            hasher.update([state.byte_0x38, state.xtype]);
            hasher.update(state.descriptor_index.to_le_bytes());
            hasher.update([state.stage_var1, state.stage_var2]);
            hasher.update(state.stage_target.x.to_le_bytes());
            hasher.update(state.stage_target.y.to_le_bytes());
            hasher.update(state.stage_target.z.to_le_bytes());
            hasher.update([u8::from(state.movement_blocked)]);
            if state.alliance_duration != 0 || state.stage_relation != 0 {
                hasher.update(b"firefly-alliance-state-v1");
                hasher.update(state.alliance_duration.to_le_bytes());
                hasher.update(state.stage_relation.to_le_bytes());
            }
            if state.parent_entity_index != 0 || state.word_0x2e != 0 {
                hasher.update(b"firefly-parent-countdown-v1");
                hasher.update(state.parent_entity_index.to_le_bytes());
                hasher.update(state.word_0x2e.to_le_bytes());
            }
            if state.parent_generation != 0 {
                hasher.update(b"firefly-parent-generation-v1");
                hasher.update(state.parent_generation.to_le_bytes());
            }
            if let Some(authored_index) = state.authored_index {
                hasher.update(b"firefly-authored-origin-v1");
                hasher.update(authored_index.to_le_bytes());
            }
        }
        hasher.update(b"authored-dragon-v2");
        for state in &self.authored_dragons {
            hasher.update(state.source_entity_index.to_le_bytes());
            if state.entity_id != state.source_entity_index {
                hasher.update(b"dragon-source-id-v1");
                hasher.update(state.entity_id.to_le_bytes());
            }
            if state.stage_var2 != 0 || state.parent_entity_index != 0 || state.stage_remaining != 0
            {
                hasher.update(b"dragon-parent-stage-v1");
                hasher.update([state.stage_var2]);
                hasher.update(state.parent_entity_index.to_le_bytes());
                hasher.update(state.parent_generation.to_le_bytes());
                hasher.update(state.stage_remaining.to_le_bytes());
            }
            if state.stage_var1 != 0 || state.stage_relation != 0 || state.alliance_duration != 0 {
                hasher.update(b"dragon-alliance-stage-v1");
                hasher.update([state.stage_var1]);
                hasher.update(state.stage_relation.to_le_bytes());
                hasher.update(state.alliance_duration.to_le_bytes());
            }
            hasher.update(state.linked_entity_index.to_le_bytes());
            hasher.update(state.word_0x36.to_le_bytes());
            hasher.update(state.control_flags.to_le_bytes());
            hasher.update([state.font_type_index, u8::from(state.movement_blocked)]);
            if state.dodge_remaining != 0 {
                hasher.update(b"dragon-dodge-v1");
                hasher.update(state.dodge_remaining.to_le_bytes());
            }
            hasher.update(state.render_yaw.to_le_bytes());
            hasher.update(state.render_pitch.to_le_bytes());
            hasher.update(state.render_roll.to_le_bytes());
            hasher.update(state.render_fov.to_le_bytes());
        }
        for part in &self.authored_dragon_parts {
            if part.control_flags != 8 {
                hasher.update(b"dragon-part-control-flags-v1");
                hasher.update(part.control_flags.to_le_bytes());
            }
            if part.word_0x24 != 0 {
                hasher.update(b"dragon-part-killer-v1");
                hasher.update(part.word_0x24.to_le_bytes());
            }
            hasher.update(part.source_entity_index.to_le_bytes());
            hasher.update(part.root_authored_index.to_le_bytes());
            hasher.update(part.entity_id.to_le_bytes());
            hasher.update(part.entity_rng.to_le_bytes());
            hasher.update(part.parent_entity_index.to_le_bytes());
            hasher.update(part.previous_entity_index.to_le_bytes());
            hasher.update(part.next_entity_index.to_le_bytes());
            hasher.update(part.word_0x36.to_le_bytes());
            hasher.update(part.pending_word_0x62.to_le_bytes());
            hasher.update(part.pending_damage.to_le_bytes());
            hasher.update(part.word_0x26.to_le_bytes());
            hasher.update([
                part.model,
                part.action,
                part.source_byte_3e,
                part.source_byte_39,
            ]);
            hasher.update(part.max_life.to_le_bytes());
            hasher.update(part.life.to_le_bytes());
            hasher.update(part.mana.to_le_bytes());
            hasher.update(part.subspell_index.to_le_bytes());
            hasher.update(part.particle_index.to_le_bytes());
            hasher.update(part.yaw.to_le_bytes());
            hasher.update(part.pitch.to_le_bytes());
            hasher.update(part.roll.to_le_bytes());
            hasher.update(part.fov.to_le_bytes());
            hasher.update(part.render_yaw.to_le_bytes());
            hasher.update(part.render_pitch.to_le_bytes());
            hasher.update(part.render_roll.to_le_bytes());
            hasher.update(part.render_fov.to_le_bytes());
            hasher.update(part.position.x.to_le_bytes());
            hasher.update(part.position.y.to_le_bytes());
            hasher.update(part.position.z.to_le_bytes());
            hasher.update([u8::from(part.drawing_enabled), u8::from(part.active)]);
        }
        hasher.update(b"authored-class5-model3-v3");
        for state in &self.authored_class5_model3 {
            hasher.update(state.source_entity_index.to_le_bytes());
            if state.entity_id != state.source_entity_index
                || state.stage_var1 != 0 || state.stage_var2 != 0
                || state.stage_relation != 0 || state.parent_entity_index != 0
                || state.stage_remaining != 0 || state.alliance_duration != 0
            {
                hasher.update(b"model3-alliance-stage-v1");
                hasher.update(state.entity_id.to_le_bytes());
                hasher.update([state.stage_var1, state.stage_var2]);
                hasher.update(state.stage_relation.to_le_bytes());
                hasher.update(state.parent_entity_index.to_le_bytes());
                hasher.update(state.stage_remaining.to_le_bytes());
                hasher.update(state.alliance_duration.to_le_bytes());
            }
            hasher.update(state.damage_dword_0x5e_94.to_le_bytes());
            hasher.update(state.word_0x32.to_le_bytes());
            hasher.update(state.word_0x34.to_le_bytes());
            hasher.update(state.word_0x36.to_le_bytes());
            hasher.update(state.control_flags.to_le_bytes());
            hasher.update([state.byte_0x43, state.byte_0x44]);
            hasher.update(state.word_0x2c.to_le_bytes());
            hasher.update(state.descriptor_index.to_le_bytes());
            hasher.update([state.last_child_root_phase]);
            hasher.update(state.render_yaw.to_le_bytes());
            hasher.update(state.render_pitch.to_le_bytes());
            hasher.update(state.render_roll.to_le_bytes());
            hasher.update(state.render_fov.to_le_bytes());
        }
        for child in &self.authored_class5_model3_children {
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.root_authored_index.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.player_owner_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.word_0x32.to_le_bytes());
            hasher.update(child.word_0x34.to_le_bytes());
            hasher.update(child.word_0x36.to_le_bytes());
            hasher.update(child.word_0x24.to_le_bytes());
            hasher.update(child.pending_word_0x62.to_le_bytes());
            hasher.update(child.word_0x26.to_le_bytes());
            hasher.update(child.word_0x96.to_le_bytes());
            hasher.update(child.damage_dword_0x5e_94.to_le_bytes());
            hasher.update(child.dword_0x10.to_le_bytes());
            hasher.update(child.minimum_speed.to_le_bytes());
            hasher.update(child.maximum_speed.to_le_bytes());
            hasher.update(child.actual_speed.to_le_bytes());
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.mana.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update([
                child.model,
                child.action,
                child.source_byte_3e,
                child.source_byte_39,
                child.byte_0x3b,
                child.byte_0x43,
                child.byte_0x44,
                child.byte_0x46,
            ]);
            hasher.update(child.word_0x2c.to_le_bytes());
            hasher.update(child.particle_index.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.pitch.to_le_bytes());
            hasher.update(child.roll.to_le_bytes());
            hasher.update(child.fov.to_le_bytes());
            hasher.update(child.render_yaw.to_le_bytes());
            hasher.update(child.render_pitch.to_le_bytes());
            hasher.update(child.render_roll.to_le_bytes());
            hasher.update(child.render_fov.to_le_bytes());
            hasher.update(child.shift_rot_x.to_le_bytes());
            hasher.update(child.shift_rot_y.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update([
                child.phase,
                u8::from(child.drawing_enabled),
                u8::from(child.active),
            ]);
        }
        hasher.update(b"authored-class5-archer-v1");
        for state in &self.authored_class5_archer {
            state.hash_source_state(&mut hasher);
        }
        for (slot, feedback) in &self.archer_player_feedback {
            hasher.update(slot.to_le_bytes());
            hasher.update(feedback.target_ticks.to_le_bytes());
        }
        for child in &self.authored_class5_archer_children {
            if (child.collision_half_width, child.collision_vertical_offset, child.collision_half_height) != (0, 30, 60) {
                hasher.update(b"archer-child-collision-v1");
                hasher.update(child.collision_half_width.to_le_bytes());
                hasher.update(child.collision_vertical_offset.to_le_bytes());
                hasher.update(child.collision_half_height.to_le_bytes());
            }
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_id.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.parent_entity_id.to_le_bytes());
            hasher.update(child.slot_generation.to_le_bytes());
            hasher.update(child.word_0x32.to_le_bytes());
            hasher.update(child.word_0x34.to_le_bytes());
            hasher.update(child.word_0x24.to_le_bytes());
            hasher.update(child.pending_word_0x62.to_le_bytes());
            hasher.update(child.word_0x26.to_le_bytes());
            hasher.update(child.word_0x96.to_le_bytes());
            hasher.update(child.dword_0x10.to_le_bytes());
            hasher.update([
                child.source_class,
                child.model,
                child.action,
                child.xtype,
                child.xsubtype,
                child.source_byte_3e,
                child.phase,
                u8::from(child.drawing_enabled),
                u8::from(child.active),
            ]);
            hasher.update(child.minimum_speed.to_le_bytes());
            hasher.update(child.maximum_speed.to_le_bytes());
            hasher.update(child.actual_speed.to_le_bytes());
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.subspell_index.to_le_bytes());
            hasher.update(child.particle_index.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.pitch.to_le_bytes());
            hasher.update(child.roll.to_le_bytes());
            hasher.update(child.fov.to_le_bytes());
            hasher.update(child.shift_rot_x.to_le_bytes());
            hasher.update(child.shift_rot_y.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
        }
        for state in &self.authored_class5_runtime {
            hasher.update(state.source_entity_index.to_le_bytes());
            hasher.update([state.byte_0x38, state.xtype]);
            hasher.update(state.descriptor_index.to_le_bytes());
            hasher.update(state.pending_damage.to_le_bytes());
            hasher.update(state.linked_head.to_le_bytes());
        }
        hasher.update(b"level2-house-resident-v1");
        self.house_residents.digest_counters(&mut hasher);
        for source in &self.house_residents {
            source.digest_behavior(&mut hasher);
            hasher.update(source.source_entity_index.to_le_bytes());
            hasher.update(source.entity_rng.to_le_bytes());
            hasher.update(source.parent_house_entity_index.to_le_bytes());
            hasher.update(source.owner_entity_index.to_le_bytes());
            hasher.update(source.attacker_entity_index.to_le_bytes());
            let semantic_kind = source.semantic_kind.as_str().as_bytes();
            hasher.update(b"semantic-creature-v1");
            hasher.update([u8::try_from(semantic_kind.len())
                .expect("semantic creature name fits one source byte")]);
            hasher.update(semantic_kind);
            hasher.update([
                source.model,
                source.action,
                source.phase,
                u8::from(source.drawing_enabled),
                u8::from(source.active),
            ]);
            hasher.update(source.life.to_le_bytes());
            hasher.update(source.position.x.to_le_bytes());
            hasher.update(source.position.y.to_le_bytes());
            hasher.update(source.position.z.to_le_bytes());
        }
        for effect in &self.beyond_sight_effects {
            hasher.update(effect.source_entity_index.to_le_bytes());
            hasher.update(effect.entity_rng.to_le_bytes());
            hasher.update(effect.holder_entity_index.to_le_bytes());
            hasher.update(effect.parent_entity_index.to_le_bytes());
            hasher.update(effect.parent_entity_id.to_le_bytes());
            hasher.update([effect.source_class, effect.model, effect.origin_subtype]);
            hasher.update(effect.subspell_index.to_le_bytes());
            hasher.update(effect.life.to_le_bytes());
            hasher.update(effect.effect_parameter.to_le_bytes());
            hasher.update(effect.actual_speed.to_le_bytes());
            hasher.update(effect.position.x.to_le_bytes());
            hasher.update(effect.position.y.to_le_bytes());
            hasher.update(effect.position.z.to_le_bytes());
            hasher.update(effect.axis_position.x.to_le_bytes());
            hasher.update(effect.axis_position.y.to_le_bytes());
            hasher.update(effect.axis_position.z.to_le_bytes());
            hasher.update(effect.yaw.to_le_bytes());
            hasher.update(effect.pitch.to_le_bytes());
            hasher.update([effect.sound_id, u8::from(effect.active)]);
        }
        for field in &self.mana_attraction_fields {
            hasher.update(field.source_entity_index.to_le_bytes());
            hasher.update(field.entity_rng.to_le_bytes());
            hasher.update(field.authored_index.to_le_bytes());
            hasher.update(field.position.x.to_le_bytes());
            hasher.update(field.position.y.to_le_bytes());
            hasher.update(field.position.z.to_le_bytes());
            hasher.update(field.radius_squared.to_le_bytes());
            hasher.update(field.max_life.to_le_bytes());
            hasher.update(field.life.to_le_bytes());
            hasher.update([field.action, u8::from(field.active)]);
        }
        for projectile in &self.fireball_projectiles {
            // Preserve the frozen public-spell state hash dialect. Creature
            // producer identity still participates in future-state identity.
            match projectile.origin {
                FireballProjectileOrigin::PlayerSpell => {}
                FireballProjectileOrigin::CastleDefense => {
                    hasher.update(b"castle-defense-fireball-origin-v1");
                }
                FireballProjectileOrigin::Firefly => {
                    hasher.update(b"firefly-fireball-origin-v1");
                }
                FireballProjectileOrigin::Dragon => {
                    hasher.update(b"dragon-fireball-origin-v1");
                }
                FireballProjectileOrigin::Worm => {
                    hasher.update(b"worm-fireball-origin-v1");
                }
                FireballProjectileOrigin::Wyvern => {
                    hasher.update(b"wyvern-fireball-origin-v1");
                }
                FireballProjectileOrigin::Creature21 => {
                    hasher.update(b"creature21-fireball-origin-v1");
                }
                FireballProjectileOrigin::Cymmerian => {
                    hasher.update(b"cymmerian-fireball-origin-v1");
                }
                FireballProjectileOrigin::Creature18 => {
                    hasher.update(b"creature18-fireball-origin-v1");
                }
                FireballProjectileOrigin::FinalBoss => {
                    hasher.update(b"final-boss-fireball-origin-v1");
                }
                FireballProjectileOrigin::Creature27 => {
                    hasher.update(b"creature27-fireball-origin-v1");
                }
                FireballProjectileOrigin::Eruption => {
                    hasher.update(b"eruption-fireball-origin-v1");
                }
            }
            if projectile.pending_damage != 0 || projectile.pending_attacker_entity_index != 0 {
                hasher.update(b"fireball-flyer-contact-v1");
                hasher.update(projectile.pending_damage.to_le_bytes());
                hasher.update(projectile.pending_attacker_entity_index.to_le_bytes());
            }
            if projectile.visual_index != crate::spells::fireball::FIREBALL_RENDER_INDEX {
                hasher.update(b"fireball-source-visual-index-v1");
                hasher.update(projectile.visual_index.to_le_bytes());
            }
            if let Some(axes) = projectile.collision_axes {
                hasher.update(b"fireball-source-collision-axes-v1");
                for value in axes { hasher.update(value.to_le_bytes()); }
            }
            if projectile.target_class != 0 || projectile.target_model != 0 {
                hasher.update(b"fireball-target-selector-v1");
                hasher.update([projectile.target_class, projectile.target_model]);
            }
            hasher.update(projectile.source_entity_index.to_le_bytes());
            hasher.update(projectile.entity_rng.to_le_bytes());
            hasher.update(projectile.owner_entity_index.to_le_bytes());
            hasher.update(projectile.holder_entity_index.to_le_bytes());
            hasher.update(projectile.source_subspell_index.to_le_bytes());
            hasher.update(projectile.source_mana.to_le_bytes());
            hasher.update([
                projectile.source_class,
                projectile.source_model,
                projectile.action,
            ]);
            hasher.update(projectile.payload.to_le_bytes());
            hasher.update(projectile.position.x.to_le_bytes());
            hasher.update(projectile.position.y.to_le_bytes());
            hasher.update(projectile.position.z.to_le_bytes());
            hasher.update(projectile.axis_position.x.to_le_bytes());
            hasher.update(projectile.axis_position.y.to_le_bytes());
            hasher.update(projectile.axis_position.z.to_le_bytes());
            hasher.update(projectile.yaw.to_le_bytes());
            hasher.update(projectile.pitch.to_le_bytes());
            hasher.update(projectile.roll.to_le_bytes());
            hasher.update(projectile.fov.to_le_bytes());
            hasher.update(projectile.actual_speed.to_le_bytes());
            hasher.update(projectile.minimum_speed.to_le_bytes());
            hasher.update(projectile.life.to_le_bytes());
            hasher.update(projectile.max_life.to_le_bytes());
            hasher.update(projectile.dword_0x10.to_le_bytes());
            hasher.update(projectile.target_source_entity_index.to_le_bytes());
            hasher.update(projectile.control_flags.to_le_bytes());
            hasher.update(projectile.source_word_2c.to_le_bytes());
            hasher.update([
                u8::from(projectile.acquisition_attempted),
                u8::from(projectile.threat_accounted),
                projectile.phase,
                u8::from(projectile.active),
                u8::from(projectile.drawing_disabled),
            ]);
        }
        hasher.update(b"level2-possession-projectile-v2");
        for projectile in &self.possession_projectiles {
            if projectile.pending_damage != 0 || projectile.pending_attacker_entity_index != 0 {
                hasher.update(b"possession-flyer-contact-v1");
                hasher.update(projectile.pending_damage.to_le_bytes());
                hasher.update(projectile.pending_attacker_entity_index.to_le_bytes());
            }
            hasher.update(projectile.source_entity_index.to_le_bytes());
            hasher.update(projectile.entity_rng.to_le_bytes());
            hasher.update(projectile.source_id_entity_index.to_le_bytes());
            hasher.update(projectile.holder_entity_index.to_le_bytes());
            hasher.update(projectile.source_mana.to_le_bytes());
            hasher.update(projectile.source_dword_10.to_le_bytes());
            hasher.update(projectile.target_source_entity_index.to_le_bytes());
            hasher.update([
                projectile.source_class,
                projectile.source_model,
                projectile.action,
                projectile.output_class,
                projectile.output_model,
                projectile.phase,
                u8::from(projectile.acquisition_attempted),
                u8::from(projectile.active),
            ]);
            if projectile.threat_accounted {
                // Preserve reset hashes for the source-zero state while
                // making the one-shot prepass transition authoritative.
                hasher.update(b"sub-159e0-threat-accounted");
            }
            hasher.update(projectile.position.x.to_le_bytes());
            hasher.update(projectile.position.y.to_le_bytes());
            hasher.update(projectile.position.z.to_le_bytes());
            hasher.update(projectile.axis_position.x.to_le_bytes());
            hasher.update(projectile.axis_position.y.to_le_bytes());
            hasher.update(projectile.axis_position.z.to_le_bytes());
            hasher.update(projectile.yaw.to_le_bytes());
            hasher.update(projectile.pitch.to_le_bytes());
            hasher.update(projectile.roll.to_le_bytes());
            hasher.update(projectile.fov.to_le_bytes());
            hasher.update(projectile.actual_speed.to_le_bytes());
            hasher.update(projectile.minimum_speed.to_le_bytes());
            hasher.update(projectile.life.to_le_bytes());
            hasher.update(projectile.max_life.to_le_bytes());
        }
        hasher.update(b"level2-possession-guidance-source-slots-v1");
        for source_slot in &self.possession_guidance_source_slots {
            hasher.update(source_slot.to_le_bytes());
        }
        hasher.update(b"level2-possession-guidance-stale-records-v1");
        for (source_slot, position) in &self.possession_guidance_stale_records {
            hasher.update(source_slot.to_le_bytes());
            hasher.update(position.x.to_le_bytes());
            hasher.update(position.y.to_le_bytes());
            hasher.update(position.z.to_le_bytes());
        }
        hasher.update(b"level2-possession-effect-v1");
        for effect in &self.possession_effects {
            if effect.pending_damage != 0 || effect.pending_attacker_entity_index != 0 {
                hasher.update(b"possession-contact-damage-v1");
                hasher.update(effect.pending_damage.to_le_bytes());
                hasher.update(effect.pending_attacker_entity_index.to_le_bytes());
            }
            if matches!(effect.source_model, 12 | 70) {
                hasher.update(b"possession-contact-clock-v1");
                hasher.update(effect.source_dword_10.to_le_bytes());
            }
            hasher.update(effect.source_entity_index.to_le_bytes());
            hasher.update(effect.entity_rng.to_le_bytes());
            hasher.update(effect.source_id_entity_index.to_le_bytes());
            hasher.update(effect.projectile_entity_index.to_le_bytes());
            hasher.update([
                effect.source_class,
                effect.source_model,
                effect.action,
                effect.phase,
                u8::from(effect.active),
            ]);
            hasher.update(effect.position.x.to_le_bytes());
            hasher.update(effect.position.y.to_le_bytes());
            hasher.update(effect.position.z.to_le_bytes());
            hasher.update(effect.yaw.to_le_bytes());
            hasher.update(effect.pitch.to_le_bytes());
            hasher.update(effect.life.to_le_bytes());
            hasher.update(effect.max_life.to_le_bytes());
        }
        if self.carriers.is_empty() {
            hasher.update([0]);
        }
        for carrier in &self.carriers {
            hasher.update([1]);
            hasher.update(carrier.id.to_le_bytes());
            hasher.update(carrier.source_entity_index.to_le_bytes());
            hasher.update(carrier.entity_rng.to_le_bytes());
            hasher.update(carrier.owner_entity_index.to_le_bytes());
            hasher.update(carrier.position.x.to_le_bytes());
            hasher.update(carrier.position.y.to_le_bytes());
            hasher.update(carrier.position.z.to_le_bytes());
            hasher.update(carrier.yaw.to_le_bytes());
            hasher.update(carrier.pitch.to_le_bytes());
            hasher.update(carrier.speed.to_le_bytes());
            hasher.update(carrier.carried_mana.to_le_bytes());
            hasher.update(carrier.life.to_le_bytes());
            hasher.update(carrier.max_life.to_le_bytes());
            hasher.update(carrier.max_mana.to_le_bytes());
            hasher.update(carrier.target_sphere_id.to_le_bytes());
            hasher.update(carrier.pending_damage.to_le_bytes());
            hasher.update(carrier.pending_attacker_entity_index.to_le_bytes());
            hasher.update([
                u8::from(carrier.returning_to_castle),
                u8::from(carrier.active),
            ]);
        }
        for projectile in &self.castle_projectiles {
            hasher.update(projectile.source_entity_index.to_le_bytes());
            hasher.update(projectile.entity_rng.to_le_bytes());
            hasher.update(projectile.owner_entity_index.to_le_bytes());
            hasher.update(projectile.holder_entity_index.to_le_bytes());
            hasher.update(projectile.source_subspell_index.to_le_bytes());
            hasher.update(projectile.source_mana.to_le_bytes());
            hasher.update([projectile.source_a4_byte_154]);
            hasher.update(projectile.position.x.to_le_bytes());
            hasher.update(projectile.position.y.to_le_bytes());
            hasher.update(projectile.position.z.to_le_bytes());
            hasher.update(projectile.axis_position.x.to_le_bytes());
            hasher.update(projectile.axis_position.y.to_le_bytes());
            hasher.update(projectile.axis_position.z.to_le_bytes());
            hasher.update(projectile.target_position.x.to_le_bytes());
            hasher.update(projectile.target_position.y.to_le_bytes());
            hasher.update(projectile.target_position.z.to_le_bytes());
            hasher.update(projectile.target_anchor.x.to_le_bytes());
            hasher.update(projectile.target_anchor.y.to_le_bytes());
            hasher.update(projectile.target_anchor.z.to_le_bytes());
            hasher.update([
                projectile.source_class,
                projectile.source_model,
                projectile.source_byte_43,
                projectile.source_byte_44,
                u8::from(projectile.site_rejected),
                u8::from(projectile.active),
                u8::from(projectile.drawing_disabled),
            ]);
            hasher.update(projectile.source_word_96.to_le_bytes());
            hasher.update(projectile.target_castle_slot.to_le_bytes());
            hasher.update(projectile.yaw.to_le_bytes());
            hasher.update(projectile.pitch.to_le_bytes());
            hasher.update(projectile.source_roll.to_le_bytes());
            hasher.update(projectile.source_fov.to_le_bytes());
            for axis in [projectile.collision_shape.vertical_offset, projectile.collision_shape.half_width,
                projectile.collision_shape.half_depth, projectile.collision_shape.half_height]
            {
                hasher.update(axis.to_le_bytes());
            }
            hasher.update(projectile.actual_speed.to_le_bytes());
            hasher.update(projectile.minimum_speed.to_le_bytes());
            hasher.update(projectile.life.to_le_bytes());
            hasher.update(projectile.max_life.to_le_bytes());
            hasher.update(projectile.control_flags.to_le_bytes());
        }
        hasher.update((self.castle.len() as u64).to_le_bytes());
        for castle in &self.castle {
            hasher.update([1]);
            hasher.update(castle.source_entity_index.to_le_bytes());
            hasher.update(castle.slot_generation.to_le_bytes());
            hasher.update(castle.owner_slot_generation.to_le_bytes());
            hasher.update(castle.source_id_entity_index.to_le_bytes());
            hasher.update(castle.player_entity_index.to_le_bytes());
            hasher.update([
                castle.source_class,
                castle.source_model,
                castle.source_byte_38,
            ]);
            hasher.update(castle.source_particle_parameter.to_le_bytes());
            hasher.update(castle.owner_entity_index.to_le_bytes());
            hasher.update(castle.position.x.to_le_bytes());
            hasher.update(castle.position.y.to_le_bytes());
            hasher.update(castle.position.z.to_le_bytes());
            hasher.update(castle.source_yaw.to_le_bytes());
            hasher.update(castle.source_roll.to_le_bytes());
            hasher.update(castle.anchor_position.x.to_le_bytes());
            hasher.update(castle.anchor_position.y.to_le_bytes());
            hasher.update(castle.anchor_position.z.to_le_bytes());
            hasher.update(castle.mana.to_le_bytes());
            hasher.update(castle.life.to_le_bytes());
            hasher.update(castle.max_life.to_le_bytes());
            hasher.update(castle.mana_capacity.to_le_bytes());
            hasher.update(castle.pending_damage.to_le_bytes());
            hasher.update(castle.pending_attacker_entity_index.to_le_bytes());
            hasher.update(castle.killer_entity_index.to_le_bytes());
            hasher.update(castle.control_flags.to_le_bytes());
            hasher.update(castle.timer.to_le_bytes());
            hasher.update([castle.phase]);
            hasher.update(castle.construction_slot.to_le_bytes());
            hasher.update(castle.defense_slot.to_le_bytes());
            hasher.update([
                castle.action,
                castle.build_state,
                castle.level,
                castle.construction_model,
                castle.construction_action,
                castle.defense_model,
                castle.defense_action,
                u8::from(castle.construction_child_active),
                u8::from(castle.defense_child_active),
                u8::from(castle.active),
            ]);
            hasher.update(castle.construction_control_flags.to_le_bytes());
            hasher.update(castle.defense_control_flags.to_le_bytes());
            hasher.update(castle.construction_parent_slot.to_le_bytes());
            hasher.update(castle.construction_owner_entity_index.to_le_bytes());
            hasher.update(castle.construction_id.to_le_bytes());
            hasher.update(castle.construction_position.x.to_le_bytes());
            hasher.update(castle.construction_position.y.to_le_bytes());
            hasher.update(castle.construction_position.z.to_le_bytes());
            hasher.update(castle.defense_parent_slot.to_le_bytes());
            hasher.update(castle.defense_owner_entity_index.to_le_bytes());
            hasher.update(castle.defense_id.to_le_bytes());
            hasher.update(castle.defense_position.x.to_le_bytes());
            hasher.update(castle.defense_position.y.to_le_bytes());
            hasher.update(castle.defense_position.z.to_le_bytes());
            for slot in castle.child_chain_slots {
                hasher.update(slot.to_le_bytes());
            }
            hasher.update(castle.child_chain_models);
            hasher.update([
                u8::from(castle.child_chain_active[0]),
                u8::from(castle.child_chain_active[1]),
            ]);
            for slot in castle.controller_chain_slots {
                hasher.update(slot.to_le_bytes());
            }
            hasher.update(castle.controller_chain_count.to_le_bytes());
            hasher.update(castle.controller_chain_head.to_le_bytes());
            hasher.update(castle.controller_chain_tail.to_le_bytes());
            hasher.update(castle.shift_pitch.to_le_bytes());
            hasher.update(castle.shift_roll.to_le_bytes());
            hasher.update(castle.shift_yaw.to_le_bytes());
            hasher.update(castle.shift_fov.to_le_bytes());
            hasher.update(castle.source_word_2e.to_le_bytes());
            hasher.update(castle.source_word_30.to_le_bytes());
            hasher.update(castle.source_word_7c.to_le_bytes());
            hasher.update(castle.source_word_80.to_le_bytes());
            hasher.update([u8::from(castle.upgrade_holder_clear_pending)]);
            for slot in castle.defender_slots {
                hasher.update(slot.to_le_bytes());
            }
            hasher.update([castle.defender_count]);
            hasher.update(castle.defender_total_mana.to_le_bytes());
            hasher.update(castle.defender_total_max_mana.to_le_bytes());
            for slot in castle.defender_target_spheres {
                hasher.update(slot.to_le_bytes());
            }
            for slot in castle.auxiliary_slots {
                hasher.update(slot.to_le_bytes());
            }
            hasher.update([castle.auxiliary_count, castle.auxiliary_cooldown]);
            for position in castle.auxiliary_positions {
                hasher.update(position.x.to_le_bytes());
                hasher.update(position.y.to_le_bytes());
                hasher.update(position.z.to_le_bytes());
            }
            for yaw in castle.auxiliary_yaws {
                hasher.update(yaw.to_le_bytes());
            }
            for roll in castle.auxiliary_rolls {
                hasher.update(roll.to_le_bytes());
            }
            for player in castle.auxiliary_player_entity_indices {
                hasher.update(player.to_le_bytes());
            }
        }
        hasher.update(self.local_player_entity_index.to_le_bytes());
        hasher.update((self.castle_links.len() as u64).to_le_bytes());
        for (&owner, &(owner_generation, slot, root_generation)) in &self.castle_links {
            hasher.update(owner.to_le_bytes());
            hasher.update(owner_generation.to_le_bytes());
            hasher.update(slot.to_le_bytes());
            hasher.update(root_generation.to_le_bytes());
        }
        for defender in &self.castle_defenders {
            defender.hash_source_state(&mut hasher);
        }
        for child in &self.castle_children {
            hasher.update(child.source_entity_index.to_le_bytes());
            hasher.update(child.entity_rng.to_le_bytes());
            hasher.update(child.id_entity_index.to_le_bytes());
            hasher.update([child.source_class]);
            hasher.update(child.parent_entity_index.to_le_bytes());
            hasher.update(child.owner_entity_index.to_le_bytes());
            hasher.update(child.player_entity_index.to_le_bytes());
            hasher.update(child.position.x.to_le_bytes());
            hasher.update(child.position.y.to_le_bytes());
            hasher.update(child.position.z.to_le_bytes());
            hasher.update(child.axis_position.x.to_le_bytes());
            hasher.update(child.axis_position.y.to_le_bytes());
            hasher.update(child.axis_position.z.to_le_bytes());
            hasher.update([child.model, child.action, u8::from(child.active)]);
            hasher.update(child.mana.to_le_bytes());
            hasher.update(child.max_mana.to_le_bytes());
            hasher.update(child.life.to_le_bytes());
            hasher.update(child.max_life.to_le_bytes());
            hasher.update(child.speed.to_le_bytes());
            hasher.update(child.target_sphere_slot.to_le_bytes());
            hasher.update(child.pending_damage.to_le_bytes());
            hasher.update(child.pending_attacker_entity_index.to_le_bytes());
            hasher.update(child.damage_attacker_entity_index.to_le_bytes());
            hasher.update(child.killer_entity_index.to_le_bytes());
            hasher.update([
                child.source_byte_3e,
                child.source_byte_39,
                child.source_byte_3b,
                child.cave_collision_cooldown,
            ]);
            hasher.update(child.source_dword_10.to_le_bytes());
            hasher.update(child.source_word_2e.to_le_bytes());
            hasher.update(child.construction_target_height.to_le_bytes());
            hasher.update(child.source_subspell_index.to_le_bytes());
            hasher.update(child.yaw.to_le_bytes());
            hasher.update(child.roll.to_le_bytes());
            hasher.update(child.visual_index.to_le_bytes());
            hasher.update(child.control_flags.to_le_bytes());
            hasher.update(child.chain_previous_slot.to_le_bytes());
            hasher.update(child.chain_next_slot.to_le_bytes());
            hasher.update([child.source_byte_43]);
            hasher.update(child.source_word_4a.to_le_bytes());
        }
        self.castle_defense.hash_into(&mut hasher);
        if let Some(footprint) = &self.castle_footprint {
            hasher.update([1, footprint.index, footprint.width, footprint.height]);
            for cell in footprint.cells() {
                hasher.update(cell);
            }
        } else {
            hasher.update([0]);
        }
        for (stage, footprint) in &self.castle_stage_footprints {
            hasher.update([*stage, footprint.index, footprint.width, footprint.height]);
            for cell in footprint.cells() {
                hasher.update(cell);
            }
        }
        hasher.update([0xff]);
        for source_entity_index in self.map_chains.linked_entity_indices() {
            hasher.update(source_entity_index.to_le_bytes());
            hasher.update(self.map_chains.tile_of(source_entity_index).to_le_bytes());
            hasher.update(
                self.map_chains
                    .old_map_entity(source_entity_index)
                    .to_le_bytes(),
            );
            hasher.update(
                self.map_chains
                    .next_entity(source_entity_index)
                    .to_le_bytes(),
            );
        }
        self.fields.palette.hash(&mut hasher);
        self.fields.hash_wind_projections(&mut hasher);
        format!("{:x}", hasher.finalize())
    }
}
