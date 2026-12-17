//! NightSpire ambient rows, emitters, and child lifetimes.

use super::events::Level1MissionEvent;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use crate::campaign::source_rng::GlobalRngSite;
use super::{Level1MissionState, mark_class10_action00_first_eligible_sound, next_rng16};
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, SourceSlot, clear_source_record};
use crate::spells::castle::source::CastleTerrainUpdate;
use crate::{FlightWorld, Position, SourceAudioCallTag, Tile, mark_source_audio_call};

/// Live class-10 village fire/smoke state reconstructed from the owner reset.
///
/// The reset comparator intentionally remains limited to its established
/// eight-field record. These fields are the additional source action state
/// consumed after frame zero by actions 0, 1, 14, and 65.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Level1AmbientEntity {
    pub source_entity_index: u16,
    pub parent_entity_index: u16,
    pub source_id: u16,
    pub position: Position,
    pub max_life: i32,
    pub life: i32,
    pub control_flags: u32,
    /// Source `dword_0x10_16`, used as the SEARCH.DAT raster selector.
    pub search_radius: u32,
    /// Source per-entity `rand_0x14_20`.
    pub entity_rng: u16,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub phase: u8,
    pub yaw: i16,
    pub pitch: i16,
    pub fov: i16,
    pub vertical_velocity: i16,
    pub actual_speed: i16,
    pub max_speed: i16,
    pub render_parameter_index: u16,
    pub animation_frame: i8,
    pub animation_limit: i8,
    pub active: bool,
    pub map_linked: bool,
    /// Last source material-effect selector (20, 21, or 22).
    pub last_material_effect: Option<u8>,
    /// The source `sub_572C0` terrain/collision branch ran this turn.
    pub collision_probe_ran: bool,
}

impl Level1AmbientEntity {
    #[must_use]
    pub const fn visible(self) -> bool {
        self.active && self.map_linked && self.control_flags & SOURCE_DISABLED_FLAG == 0
    }
}

pub(super) fn validate_initial_ambient_entities(
    source_slots: &[SourceSlot],
    ambient_entities: &[Level1AmbientEntity],
) -> Result<(), String> {
    if ambient_entities.is_empty() {
        return Ok(());
    }
    let mut ordered = ambient_entities.to_vec();
    ordered.sort_unstable_by_key(|entity| entity.source_entity_index);
    if ordered
        .windows(2)
        .any(|pair| pair[0].source_entity_index == pair[1].source_entity_index)
    {
        return Err("Level 1 ambient reset contains a duplicate source slot".to_owned());
    }
    for entity in &ordered {
        let Some(source) = source_slots.get(usize::from(entity.source_entity_index)) else {
            return Err(format!(
                "Level 1 ambient source slot {} is outside the source arena",
                entity.source_entity_index
            ));
        };
        if !entity.active
            || !source.active
            || (entity.class, entity.model, entity.action)
                != (source.class, source.model, source.action)
            || entity.class != 10
        {
            return Err(format!(
                "Level 1 ambient source slot {} does not match its reset row",
                entity.source_entity_index
            ));
        }
    }
    let family = |model, action| {
        ordered
            .iter()
            .filter(|entity| entity.model == model && entity.action == action)
            .map(|entity| entity.source_entity_index)
            .collect::<Vec<_>>()
    };
    let emitters = family(60, 65);
    let fires = family(1, 1);
    let smoke = family(14, 14);
    let children = family(0, 0);
    if (fires.len(), emitters.len(), smoke.len(), children.len()) != (8, 9, 9, 14) {
        return Err(format!(
            "Level 1 ambient reset census changed: fires {}, emitters {}, smoke {}, children {}",
            fires.len(),
            emitters.len(),
            smoke.len(),
            children.len()
        ));
    }
    for (child, parent) in smoke.iter().zip(emitters.iter()) {
        let entity = ordered
            .iter()
            .find(|entity| entity.source_entity_index == *child)
            .expect("ambient source slot is present");
        if entity.parent_entity_index != *parent {
            return Err(format!(
                "Level 1 smoke child {child} no longer follows emitter {parent}"
            ));
        }
    }
    let expected_fire_children = [2_usize, 3, 1, 1, 1, 1, 3, 2];
    for (parent, expected) in fires.iter().zip(expected_fire_children) {
        let actual = ordered
            .iter()
            .filter(|entity| entity.model == 0 && entity.parent_entity_index == *parent)
            .count();
        if actual != expected {
            return Err(format!(
                "Level 1 fire {parent} has {actual} children, expected {expected}"
            ));
        }
    }
    Ok(())
}

impl Level1MissionState {
    pub(super) fn step_ambient_slot<W: FlightWorld>(&mut self, world: &W, source_slot: u16) {
        let index = usize::from(source_slot);
        let Some(mut ambient) = self.ambient_entities[index].take() else {
            return;
        };
        ambient.last_material_effect = None;
        ambient.collision_probe_ran = false;
        let reclaim = match (ambient.model, ambient.action) {
            (0, 0) => self.step_ambient_child(world, &mut ambient),
            (1, 1) => self.step_ambient_fire(&mut ambient),
            // `ApplyEvents_498A0` rejects model 14 before consulting action
            // slot 14. It sets the disabled byte, advances phase, and calls
            // `sub_57F20` immediately because that byte is now non-zero.
            (14, 14) => {
                ambient.control_flags |= SOURCE_DISABLED_FLAG;
                true
            }
            (60, 65) => self.step_ambient_emitter(&mut ambient),
            _ => true,
        };
        ambient.phase = ambient.phase.wrapping_add(1);
        let still_owns_slot =
            self.arena.pool.occupant(source_slot) == Some(SourceOccupant::Ambient(source_slot));
        if reclaim && still_owns_slot && self.ambient_entities[index].is_none() {
            self.arena.pool.reclaim_slot_immediately(source_slot);
            clear_source_record(&mut self.arena.slots[index]);
        } else if still_owns_slot && self.ambient_entities[index].is_none() {
            self.ambient_entities[index] = Some(ambient);
        }
    }

    pub(super) fn step_ambient_fire(&mut self, fire: &mut Level1AmbientEntity) -> bool {
        let before = fire.life;
        fire.life = fire.life.wrapping_sub(1);
        if before < 0 {
            fire.control_flags |= SOURCE_DISABLED_FLAG;
            return true;
        }
        if fire.control_flags & 2 == 0 {
            fire.control_flags |= 2;
            mark_source_audio_call(SourceAudioCallTag::AmbientFireAction01FirstEligibleSound);
            self.events.push(Level1MissionEvent::MissionSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::AmbientFireStart,
                sound_id: 3,
                source_entity_index: fire.source_entity_index,
                position: fire.position,
                random_state: self.global_rng,
            });
        }
        // SEARCH.DAT bitmap zero is the four-pixel 2x2 center block. The
        // loader rewrites it relative to its first pixel, yielding this exact
        // `sub_10130` order for every Level 1 fire (dword_0x10 == 0).
        for (temp_x, temp_y) in [(0_i32, 0_i32), (1, 0), (0, 1), (1, 1)] {
            fire.entity_rng = next_rng16(fire.entity_rng);
            if fire.entity_rng % 157 < 79 {
                continue;
            }
            fire.entity_rng = next_rng16(fire.entity_rng);
            let x =
                i32::from(fire.position.x) - 96 + 192 * temp_x + i32::from(fire.entity_rng % 129)
                    - 64;
            fire.entity_rng = next_rng16(fire.entity_rng);
            let y =
                i32::from(fire.position.y) - 96 + 192 * temp_y + i32::from(fire.entity_rng % 129)
                    - 64;
            let position = Position {
                x: x as u16,
                y: y as u16,
                z: fire.position.z,
            };
            let _ = self.spawn_ambient_fire_child(position, fire);
        }
        false
    }

    pub(super) fn spawn_ambient_fire_child(
        &mut self,
        position: Position,
        parent: &Level1AmbientEntity,
    ) -> Option<u16> {
        let source_slot = self.allocate_source_slot(SourceOccupant::Ambient(u16::MAX))?;
        self.arena
            .pool
            .replace_occupant(source_slot, SourceOccupant::Ambient(source_slot));
        let child = Level1AmbientEntity {
            source_entity_index: source_slot,
            parent_entity_index: parent.source_entity_index,
            source_id: parent.source_id,
            position,
            max_life: 8,
            life: 8,
            control_flags: 0x000a_0084,
            search_radius: 0,
            entity_rng: source_slot.wrapping_add(self.global_rng as u16),
            class: 10,
            model: 0,
            action: 0,
            phase: source_slot as u8,
            yaw: parent.yaw,
            pitch: 128,
            fov: 128,
            vertical_velocity: 0,
            actual_speed: 16,
            max_speed: 0,
            render_parameter_index: 7,
            animation_frame: 0,
            animation_limit: 16,
            active: true,
            map_linked: true,
            last_material_effect: None,
            collision_probe_ran: false,
        };
        self.ambient_entities[usize::from(source_slot)] = Some(child);
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_slot,
            SourceOccupant::Ambient(source_slot),
            self.global_rng,
        );
        let record = &mut self.arena.slots[usize::from(source_slot)];
        record.active = true;
        record.class = 10;
        record.model = 0;
        record.action = 0;
        record.phase = child.phase;
        record.entity_rng = 0;
        record.control_flags = child.control_flags;
        Some(source_slot)
    }

    pub(super) fn step_ambient_emitter(&mut self, emitter: &mut Level1AmbientEntity) -> bool {
        let before = emitter.life;
        emitter.life = emitter.life.wrapping_sub(1);
        if before < 0 {
            emitter.control_flags |= SOURCE_DISABLED_FLAG;
            return true;
        }
        let mut position = emitter.position;
        emitter.entity_rng = next_rng16(emitter.entity_rng);
        position.x = position.x.wrapping_add(emitter.entity_rng % 160);
        emitter.entity_rng = next_rng16(emitter.entity_rng);
        position.z = position.z.wrapping_add((emitter.entity_rng % 160) as i16);

        // `AddParticleSmoke0A_3D_32420` calls SetParticleSmoke3C directly:
        // the stored draw precedes NewEvent whether allocation uses an
        // ordinary slot, replaces an eligible row, or fails completely.
        self.advance_global_rng(emitter.source_entity_index, GlobalRngSite::Model60Smoke);
        let Some(source_slot) = self.allocate_source_slot(SourceOccupant::Ambient(u16::MAX)) else {
            return false;
        };
        self.arena
            .pool
            .replace_occupant(source_slot, SourceOccupant::Ambient(source_slot));
        let child_rng = next_rng16(source_slot.wrapping_add(self.global_rng as u16));
        emitter.entity_rng = next_rng16(emitter.entity_rng);
        let actual_speed = i16::try_from(child_rng % 53 + 51)
            .expect("ambient smoke speed fits i16")
            .wrapping_add(emitter.actual_speed)
            .wrapping_add((emitter.entity_rng % 77) as i16);
        let child = Level1AmbientEntity {
            source_entity_index: source_slot,
            parent_entity_index: emitter.source_entity_index,
            source_id: source_slot,
            position,
            max_life: 32,
            life: 32,
            control_flags: 0x0002_0004,
            search_radius: 0,
            entity_rng: child_rng,
            class: 10,
            model: 14,
            action: 14,
            phase: source_slot as u8,
            yaw: 0,
            pitch: 30,
            fov: 25,
            vertical_velocity: 0,
            actual_speed,
            max_speed: 30,
            render_parameter_index: 9,
            animation_frame: 0,
            animation_limit: 1,
            active: true,
            map_linked: true,
            last_material_effect: None,
            collision_probe_ran: false,
        };
        self.ambient_entities[usize::from(source_slot)] = Some(child);
        let record = &mut self.arena.slots[usize::from(source_slot)];
        record.active = true;
        record.class = 10;
        record.model = 14;
        record.action = 14;
        record.phase = child.phase;
        record.entity_rng = 0;
        record.control_flags = child.control_flags;
        false
    }

    pub(super) fn step_ambient_child<W: FlightWorld>(
        &mut self,
        world: &W,
        child: &mut Level1AmbientEntity,
    ) -> bool {
        if child.search_radius & 3 != 0 {
            child.search_radius = child.search_radius.wrapping_sub(1);
            return false;
        }
        child.life = child.life.wrapping_sub(1);
        if child.life < -1 {
            child.control_flags |= SOURCE_DISABLED_FLAG;
            return true;
        }
        let ground = world.ground_height(child.position);
        if child.control_flags & 2 == 0 {
            child.control_flags &= !1;
            let tile = Tile {
                x: child.position.x.wrapping_add(128).to_be_bytes()[0],
                y: child.position.y.wrapping_add(128).to_be_bytes()[0],
            };
            let terrain_type = world.terrain_type(child.position);
            let material = world.material_mask(child.position);
            child.last_material_effect = match terrain_type {
                26 => Some(20),
                10 => Some(21),
                11 => Some(22),
                _ => None,
            };
            if let Some(target_type) = child.last_material_effect {
                self.castle_terrain_updates
                    .push(CastleTerrainUpdate::AmbientMaterial {
                        position: child.position,
                        in_type: child.control_flags.to_le_bytes()[2],
                        target_type,
                    });
            }
            let source_outside_6_to_34 = terrain_type < 6 || terrain_type > 34;
            if child.last_material_effect.is_none()
                && source_outside_6_to_34
                && world.angle_flags(tile) & 7 != 1
                && i32::from(child.position.z) - i32::from(ground) <= 128
                && material & 1 == 0
            {
                child.entity_rng = next_rng16(child.entity_rng);
                child.collision_probe_ran = true;
                let height_delta = -i8::try_from(child.entity_rng % 7)
                    .expect("ambient collision vertical delta fits i8");
                self.castle_terrain_updates
                    .push(CastleTerrainUpdate::AmbientCollision {
                        position: child.position,
                        height_delta,
                    });
            }
            child.control_flags |= 2;
            child.entity_rng = next_rng16(child.entity_rng);
            child.vertical_velocity =
                i16::try_from(child.entity_rng % 65).expect("ambient velocity fits i16") - 32;
            mark_class10_action00_first_eligible_sound();
            self.events.push(Level1MissionEvent::MissionSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::AmbientChildStart,
                sound_id: 3,
                source_entity_index: child.source_entity_index,
                position: child.position,
                random_state: self.global_rng,
            });
        }
        if child.position.z > ground {
            child.position.z = child.position.z.wrapping_add(child.vertical_velocity);
        }
        if child.position.z <= ground {
            child.position.z = ground;
        }
        if let Some(ceiling) = world.ceiling_height(child.position) {
            child.position.z = child.position.z.min(ceiling.wrapping_sub(child.fov));
        }
        if child.animation_frame < child.animation_limit {
            child.animation_frame = child.animation_frame.wrapping_add(1);
        }
        false
    }
}
