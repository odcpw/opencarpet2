//! Source projectile placement and aim at the holder's allocation boundary.

use crate::campaign::source_arena::SourceArena;
use crate::level_definition::PossessionProperties;
use crate::native_world::{
    EntitySnapshot, EntitySpecialRelation, CampaignSpellState,
    PLAYER_LEGACY_RECORD_BYTES, POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT,
    POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET, PlayerSnapshot, SessionTerrain,
};
use crate::{FlightWorld, Position};

pub(super) fn launch_position(parent: &EntitySnapshot, terrain: &SessionTerrain) -> Position {
    let mut position = parent.position;
    let hand = if parent.control_flags & 0x0100 != 0 {
        Some(parent.yaw.wrapping_sub(512))
    } else if parent.control_flags & 0x0200 != 0 {
        Some(parent.yaw.wrapping_add(512))
    } else {
        None
    };
    if let Some(yaw) = hand {
        crate::move_entity(&mut position, yaw, 0, 256);
        if terrain.ground_height(position) > position.z {
            position = parent.position;
        }
    }
    position.z = position.z.wrapping_add(parent.array_fov());
    position
}

pub(super) fn saved_player_aim(player: &PlayerSnapshot) -> Option<(i16, i16)> {
    let bytes = player
        .record
        .get(PLAYER_LEGACY_RECORD_BYTES + 24..PLAYER_LEGACY_RECORD_BYTES + 28)?;
    Some((
        i16::from_le_bytes([bytes[0], bytes[1]]),
        i16::from_le_bytes([bytes[2], bytes[3]]),
    ))
}

pub(super) struct PossessionLaunch<'a> {
    pub(super) arena: &'a mut SourceArena,
    pub(super) terrain: &'a mut SessionTerrain,
    pub(super) spells: &'a CampaignSpellState,
    pub(super) players: &'a [PlayerSnapshot],
}

impl PossessionLaunch<'_> {
    /// Allocate and place the flyer, including when NewEvent replaces its own parent.
    pub(super) fn spawn(
        self,
        holder: &EntitySnapshot,
        parent: &EntitySnapshot,
        life: u8,
        properties: PossessionProperties,
    ) -> Option<u16> {
        let owner_slot = holder.source_spell_parent_entity_index();
        let slot = self.arena.allocate_source_slot_with_terrain(self.terrain)?;
        let alias = slot == owner_slot;
        // NewEvent zeroes the same memory that supplied &parent.position.
        let (source_id, position, yaw, pitch, speed, mut axis) = if alias {
            let global = self.spells.global_special_state;
            let height = if life == 0 {
                POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT
            } else {
                2 * POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET
            };
            let position = Position {
                z: height,
                ..Position::default()
            };
            (
                slot,
                position,
                global.input_yaw,
                global.input_pitch,
                properties.projectile_speed,
                position,
            )
        } else {
            let position = launch_position(parent, self.terrain);
            let (aim_yaw, aim_pitch) = match parent.special_relation {
                EntitySpecialRelation::GlobalSpecialState => (
                    self.spells.global_special_state.input_yaw,
                    self.spells.global_special_state.input_pitch,
                ),
                EntitySpecialRelation::PlayerState(index)
                    if index == self.spells.local_player.slot =>
                {
                    let aux = self.spells.beyond_sight_auxiliary();
                    (aux.next_entity, aux.entity_index2)
                }
                EntitySpecialRelation::PlayerState(index) => self
                    .players
                    .iter()
                    .find(|player| player.slot == index)
                    .and_then(saved_player_aim)
                    .unwrap_or((0, 0)),
                _ => (0, 0),
            };
            (
                parent.source_id,
                position,
                aim_yaw.wrapping_add(parent.yaw),
                aim_pitch.wrapping_add(parent.pitch),
                parent.actual_speed,
                parent.position,
            )
        };
        crate::move_entity(
            &mut axis,
            yaw,
            pitch,
            if life == 0 {
                properties.basic_aim_distance
            } else {
                properties.tiered_aim_distance
            },
        );
        // Reset raw mirrors for both free and replacement paths before
        // publishing the new typed incarnation and its global A4 relation.
        self.arena.retire_previous_source_projection(slot);
        let born = self
            .arena
            .objects
            .initialize_possession_projectile_with_source_payload(
                slot,
                position,
                source_id,
                holder.index,
                yaw,
                pitch,
                speed,
                axis,
                life,
                self.spells.effective_holder_power(holder),
                holder.mana,
                properties,
            )?;
        crate::world::effects::sync_position(self.arena, self.terrain, born, position, true, false)
            .expect("source-allocated Possession flyer retains map membership");
        Some(born)
    }
}
