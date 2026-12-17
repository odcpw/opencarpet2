//! Project opening mission source rows into sprite dispositions.

use super::Level1MissionState;
use super::source_pool::SourceOccupant;
use crate::source_sprite_tmap::{
    Level1SourceSpriteState, SourceSpriteContractRow, SourceSpriteDisposition, SpeedTrailSprite,
    legacy_route_for_spawn_kind, level1_source_sprite_dispositions, source_sprite_dispositions,
    unknown_source_sprite_tuple,
};
use crate::{FlightState, Position};
use std::collections::BTreeSet;

impl Level1MissionState {
    /// Aggregate current state for the pure source tuple constructor.
    pub fn source_sprite_dispositions(
        &self,
        player: &FlightState,
    ) -> Result<Vec<SourceSpriteDisposition>, String> {
        let control_flags = |source_entity_index: u16| {
            self.arena
                .slots
                .get(usize::from(source_entity_index))
                .map_or(0, |source| source.control_flags)
        };
        let residents = self.dynamic_residents().copied().collect::<Vec<_>>();
        let resident_flags = residents
            .iter()
            .map(|resident| {
                (
                    resident.source_entity_index,
                    control_flags(resident.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        let association_flags = self
            .castle_associations
            .iter()
            .map(|value| {
                (
                    value.source_entity_index,
                    control_flags(value.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        let controller_flags = self
            .castle_defense_controllers
            .iter()
            .map(|value| {
                (
                    value.source_entity_index,
                    control_flags(value.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        let shot_flags = self
            .castle_defense_shots
            .iter()
            .map(|value| {
                (
                    value.source_entity_index,
                    control_flags(value.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        let sphere_flags = self
            .mana_spheres
            .iter()
            .map(|value| {
                (
                    value.source_entity_index,
                    control_flags(value.source_entity_index),
                )
            })
            .collect::<Vec<_>>();
        let neutral_owner_entity_indices = self
            .arena
            .slots
            .iter()
            .enumerate()
            .filter_map(|(source_entity_index, source)| {
                (source.active && source.class == 10)
                    .then(|| u16::try_from(source_entity_index).expect("source slot fits u16"))
            })
            .collect::<Vec<_>>();
        level1_source_sprite_dispositions(Level1SourceSpriteState {
            player,
            player_action: self.player_action,
            player_control_flags: (player.entity_index != 0
                && self
                    .arena
                    .slots
                    .get(usize::from(player.entity_index))
                    .is_some_and(|slot| slot.active))
            .then(|| control_flags(player.entity_index)),
            neutral_owner_entity_indices: &neutral_owner_entity_indices,
            residents: &residents,
            resident_control_flags: &resident_flags,
            death_bursts: &self.death_bursts,
            player_death_marker: self.player_death_marker,
            player_death_marker_control_flags: self
                .player_death_marker
                .map_or(0, |marker| control_flags(marker.source_entity_index)),
            castle_associations: &self.castle_associations,
            castle_association_control_flags: &association_flags,
            castle_defense_controllers: &self.castle_defense_controllers,
            castle_defense_control_flags: &controller_flags,
            castle_defense_shots: &self.castle_defense_shots,
            castle_defense_shot_control_flags: &shot_flags,
            mana_spheres: &self.mana_spheres,
            mana_sphere_control_flags: &sphere_flags,
            castle_construction: self.castle_construction,
            visit_speed_trails: &|visit| {
                for trail in &self.speed_trails {
                    visit(SpeedTrailSprite {
                        source_entity_index: trail.source_entity_index,
                        position: trail.position,
                        class: trail.class,
                        model: trail.model,
                        action: trail.action,
                        active: trail.active,
                    });
                }
            },
        })
    }

    /// Qualify every non-imported source occupant not already represented by
    /// a concrete CP2 submission.
    ///
    /// The source pool proves the allocation family; the live source row must
    /// still match its constructor shape before the typed contract can select
    /// a legacy compositor family or an explicit exclusion.
    pub fn source_sprite_legacy_dispositions(
        &self,
        concrete_source_indices: &BTreeSet<u16>,
    ) -> Result<Vec<SourceSpriteDisposition>, String> {
        let mut rows = Vec::new();
        for (source_entity_index, occupant) in self.arena.pool.occupants.iter().enumerate().skip(1)
        {
            let Some(occupant) = *occupant else {
                continue;
            };
            let source_entity_index =
                u16::try_from(source_entity_index).expect("source slot fits u16");
            if concrete_source_indices.contains(&source_entity_index)
                || matches!(
                    occupant,
                    SourceOccupant::Reserved | SourceOccupant::ImportedLive
                )
            {
                continue;
            }
            let record = self.arena.slots[usize::from(source_entity_index)];
            if !occupant.dynamic_shape_matches(record) {
                return Err(unknown_source_sprite_tuple(
                    source_entity_index,
                    record.class,
                    record.model,
                    record.action,
                    0,
                ));
            }
            rows.push(SourceSpriteContractRow {
                source_entity_index,
                position: Position::default(),
                yaw: 0,
                pitch: 0,
                roll: 0,
                control_flags: record.control_flags,
                class: record.class,
                model: record.model,
                action: record.action,
                xclass: 0,
                xmodel: 0,
                route: legacy_route_for_spawn_kind(occupant.source_spawn_kind()?)?,
            });
        }
        source_sprite_dispositions(rows)
    }
}
