//! Level 2 class-5/model-9 action-72 transition and action-73 movement.

use crate::{FlightWorld, Position};

use crate::native_world::*;

/// Transfer the frozen set of legacy typed Skeletons before list capture.
pub(crate) fn promote_authored_before_source_lists(
    arena: &mut crate::campaign::source_arena::SourceArena,
    particles: &[ParticleParameter],
    parameters: &[[u8; ENTITY_PARAMETER_BYTES]],
) -> std::result::Result<(), String> {
    let slots = arena
        .authored_class5()
        .iter()
        .filter(|row| row.active && row.model == 9)
        .map(|row| row.source_entity_index)
        .collect::<Vec<_>>();
    for slot in slots {
        arena.promote_authored_skeleton(
            slot,
            particles,
            &parameters[usize::from(campaign_shared_families::MC2_SKELETON_ASSETS.descriptor)],
        )?;
    }
    Ok(())
}

impl crate::campaign::source_arena::SourceArena {
    /// Move the legacy typed Skeleton into the ordinary lossless carrier at
    /// its existing address. This is representation transfer, not a birth:
    /// allocation, RNG, intrusive links and the source generation stay put.
    pub(crate) fn promote_authored_skeleton(
        &mut self,
        slot: u16,
        particles: &[ParticleParameter],
        descriptor: &[u8],
    ) -> std::result::Result<bool, String> {
        use crate::campaign::source_arena::CreatureRootOrigin;
        let Some(source) = self.objects.authored_class5.iter()
            .find(|row| row.active && row.model == 9 && row.source_entity_index == slot).copied()
        else { return Ok(false); };
        let runtime = self.objects.authored_class5_runtime.iter()
            .find(|row| row.source_entity_index == slot).copied()
            .unwrap_or(ImportedCreatureRuntime {
                source_entity_index: slot, byte_0x38: 1, xtype: 3,
                descriptor_index: campaign_shared_families::MC2_SKELETON_ASSETS.descriptor,
                pending_damage: 0, linked_head: 0,
            });
        let handle = self.handle(slot).ok_or_else(|| format!("Skeleton {slot} lost its address"))?;
        let particle = particles.get(usize::from(source.particle_index))
            .ok_or_else(|| format!("Skeleton {slot} has no current particle"))?;
        let pose = campaign_shared_families::ParticlePose {
            animation_limit: particle.animation_limit().ok_or("Skeleton particle has no animation limit")?,
            array_yaw: (particle.rotation_speed / 2) as i16,
            array_pitch: (particle.speed / 2) as i16,
            array_roll: (particle.speed / 2) as i16,
            array_fov: (particle.rotation_speed / 2) as i16,
        };
        let scan_period = descriptor.get(26..28)
            .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
            .filter(|period| *period != 0).ok_or("Skeleton descriptor has no scan period")?;
        let mut raw = campaign_shared_families::construct_skeleton_source(
            slot, source.entity_rng, source.position, source.source_byte_3e, scan_period, pose,
        );
        raw.set_source_action(source.action);
        raw.set_entity_rng(source.entity_rng);
        raw.set_max_life(source.max_life);
        raw.set_life(source.life);
        raw.set_mana(source.mana);
        raw.max_mana = source.max_mana;
        raw.record[144..148].copy_from_slice(&source.max_mana.to_le_bytes());
        raw.set_actual_speed(source.actual_speed);
        raw.record[136..138].copy_from_slice(&source.minimum_speed.to_le_bytes());
        raw.record[138..140].copy_from_slice(&source.maximum_speed.to_le_bytes());
        raw.set_subspell_index(source.subspell_index);
        raw.set_source_dword_10(source.dword_0x10);
        raw.set_yaw(source.yaw);
        raw.set_pitch(source.pitch);
        raw.set_source_roll(source.roll);
        raw.set_fov(source.fov);
        raw.record[98..102].copy_from_slice(&runtime.pending_damage.to_le_bytes());
        for (offset, value) in [(40, source.word_0x24), (42, source.word_0x26),
            (56, runtime.linked_head), (102, source.pending_word_0x62), (154, source.word_0x96_150)] {
            raw.record[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
        }
        raw.record[60] = runtime.byte_0x38;
        raw.record[61] = source.source_byte_39;
        raw.record[63] = source.byte_0x3b;
        raw.record[69] = runtime.xtype;
        raw.record[74] = source.byte_0x46_70;
        raw.particle_parameter_index = Some(source.particle_index);
        raw.record[94..96].copy_from_slice(&source.particle_index.to_le_bytes());
        raw.record[88..90].copy_from_slice(&source.shift_rot_x.to_le_bytes());
        raw.record[90..92].copy_from_slice(&source.shift_rot_x.to_le_bytes());
        raw.record[92..94].copy_from_slice(&source.shift_rot_y.to_le_bytes());
        raw.parameter_relation = Some(runtime.descriptor_index);
        raw.record[164..168].copy_from_slice(&(u32::from(runtime.descriptor_index) + 1).to_le_bytes());
        raw.set_map_links(self.objects.map_chains.old_map_entity(slot), self.objects.map_chains.next_entity(slot));
        raw.next_relation = self.entities[usize::from(slot)].next_relation;
        raw.record[4..8].copy_from_slice(&self.entities[usize::from(slot)].record[4..8]);
        raw.set_source_player_entity_index(*self.objects.source_owner.get(&slot).unwrap_or(&0));
        if !source.drawing_enabled { raw.disable_drawing(); }
        self.objects.authored_class5.retain(|row| row.source_entity_index != slot);
        self.objects.authored_class5_runtime.retain(|row| row.source_entity_index != slot);
        self.entities[usize::from(slot)] = raw;
        if self.handle(slot) != Some(handle) || !self.bind_raw_creature_origin(
            handle, CreatureKind::Skeleton,
            CreatureRootOrigin::AuthoredRecord { authored_record: source.authored_index },
        ) {
            return Err(format!("Skeleton {slot} changed identity during promotion"));
        }
        Ok(true)
    }

    /// Complete the ordinary 68BF0 prepass for the opening families which
    /// retain multipart projections. Other families run their own adapter.
    /// Membership is frozen before callbacks; child links read live occupants.
    pub(crate) fn step_opening_creature_proximity(
        &mut self,
        models: &[Vec<u16>; 29],
        player: Position,
    ) {
        self.step_opening_creature_proximity_for_players(models, &[player]);
    }

    pub(crate) fn step_opening_creature_proximity_for_players(
        &mut self,
        models: &[Vec<u16>; 29],
        players: &[Position],
    ) {
        for model in [0, 3, 9, 19] {
            for &slot in &models[model] {
                let Some(index) = self.objects.authored_class5.iter().position(|row| {
                    row.active && row.source_entity_index == slot && usize::from(row.model) == model
                }) else {
                    self.step_raw_creature_proximity_for_players(&[slot], players);
                    continue;
                };
                let (flags, mut child) = match model {
                    0 => (
                        self.objects
                            .authored_dragons
                            .iter()
                            .find(|row| row.source_entity_index == slot)
                            .map_or(0, |row| row.control_flags),
                        self.objects
                            .authored_class5_runtime
                            .iter()
                            .find(|row| row.source_entity_index == slot)
                            .map_or(0, |row| row.linked_head),
                    ),
                    3 => self
                        .objects
                        .authored_class5_model3
                        .iter()
                        .find(|row| row.source_entity_index == slot)
                        .map_or((0, 0), |row| (row.control_flags, row.word_0x34)),
                    19 => (
                        self.objects
                            .authored_fireflies
                            .iter()
                            .find(|row| row.source_entity_index == slot)
                            .map_or(0, |row| row.control_flags),
                        0,
                    ),
                    _ => (0, 0),
                };
                let root = &mut self.objects.authored_class5[index];
                let Some(player) =
                    crate::native_world::creatures::proximity::nearest_player_position(
                        root.position,
                        players,
                    )
                else {
                    continue;
                };
                let Some(value) = crate::native_world::creatures::authored::step_root_proximity(root, flags, player) else {
                    continue;
                };
                for _ in 0..self.entities.len() {
                    if child == 0 {
                        break;
                    }
                    if let Some(part) = self
                        .objects
                        .authored_dragon_parts
                        .iter_mut()
                        .find(|part| part.source_entity_index == child && part.active)
                    {
                        part.source_byte_39 = value;
                        child = part.next_entity_index;
                    } else if let Some(part) = self
                        .objects
                        .authored_class5_model3_children
                        .iter_mut()
                        .find(|part| part.source_entity_index == child && part.active)
                    {
                        part.source_byte_39 = value;
                        child = part.word_0x34;
                    } else if let Some(part) = self.entities.get_mut(usize::from(child)) {
                        part.record[61] = value;
                        child = part.word_34();
                    } else {
                        break;
                    }
                }
            }
        }
    }

    /// Authored `sub_4A310 -> sub_4BBB0` uses the same lossless carrier and
    /// action family as reset-imported and converted Skeletons.
    pub(crate) fn allocate_authored_skeleton_raw(
        &mut self,
        authored_record: u16,
        mut position: Position,
        max_life: i32,
        stage_index: Option<u8>,
        terrain: &mut SessionTerrain,
        particles: &[ParticleParameter],
        descriptor: &[u8],
    ) -> std::result::Result<Option<u16>, String> {
        use crate::campaign::source_arena::CreatureRootOrigin;
        use crate::level_definition::CreatureKind;
        if max_life <= 0 || descriptor.len() < 34 {
            return Err("Skeleton requires positive life and descriptor 80".into());
        }
        let scan_period = u16::from_le_bytes([descriptor[26], descriptor[27]]);
        if scan_period == 0 {
            return Err("Skeleton descriptor scan period is zero".into());
        }
        let particle = particles
            .get(usize::from(campaign_shared_families::MC2_SKELETON_ASSETS.initial_particle))
            .ok_or_else(|| "Skeleton requires particle 220".to_owned())?;
        let pose = campaign_shared_families::ParticlePose {
            animation_limit: particle
                .animation_limit()
                .ok_or_else(|| "Skeleton particle 220 has invalid animation mode".to_owned())?,
            array_yaw: (particle.rotation_speed / 2) as i16,
            array_pitch: (particle.speed / 2) as i16,
            array_roll: (particle.speed / 2) as i16,
            array_fov: (particle.rotation_speed / 2) as i16,
        };
        let Some(slot) = self.allocate_source_slot_with_terrain(terrain) else {
            return Ok(None);
        };
        let seed = self.objects.new_event_rng(slot);
        let phase = self.objects.class5_model9_constructor_phase;
        self.objects.class5_model9_constructor_phase = phase.wrapping_add(1);
        position.z = terrain.ground_height(position);
        let mut row = campaign_shared_families::construct_skeleton_source(
            slot,
            seed,
            position,
            phase,
            scan_period,
            pose,
        );
        row.bind_frame_zero_max_life(max_life);
        // Skeleton defers sub_12330 until its emergence countdown finishes.
        row.record[78..80].copy_from_slice(&u16::from(stage_index.unwrap_or(0)).to_le_bytes());
        let rng = row.entity_rng;
        self.entities[usize::from(slot)] = row;
        self.objects.source_rng.insert(slot, rng);
        crate::world::effects::sync_position(self, terrain, slot, position, true, false)?;
        let material_mask =
            u32::from_le_bytes(descriptor[20..24].try_into().expect("descriptor width"));
        let clearance = i16::from_le_bytes([descriptor[12], descriptor[13]]);
        if campaign_shared_families::skeleton_placement_blocked(
            terrain,
            position,
            material_mask,
            clearance,
        ) {
            crate::world::effects::sync_position(self, terrain, slot, position, false, false)?;
            self.entities[usize::from(slot)].reclaim_source_row();
            self.objects.release_slot(slot, Some(rng));
            return Ok(None);
        }
        let handle = self
            .handle(slot)
            .ok_or_else(|| format!("Skeleton constructor lost slot {slot}"))?;
        if !self.bind_raw_creature_origin(
            handle,
            CreatureKind::Skeleton,
            CreatureRootOrigin::AuthoredRecord { authored_record },
        ) {
            return Err(format!(
                "Skeleton constructor lost identity for slot {slot}"
            ));
        }
        Ok(Some(slot))
    }
}

#[cfg(test)]
mod tests;
