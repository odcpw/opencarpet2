//! Assemble live source-row views for opening mission dispatch.

use crate::FlightState;
use crate::campaign::mc2_rules::effects::{
    DEATH_BURST_ACTION, DEATH_BURST_CLASS, DEATH_BURST_MODEL, GROUND_FIRE_COLLISION_HALF_HEIGHT,
    GROUND_FIRE_COLLISION_HALF_WIDTH, GROUND_FIRE_COLLISION_VERTICAL_OFFSET,
    GROUND_FIRE_CONSTRUCTOR_LIFE, GROUND_FIRE_MODEL,
};
use crate::campaign::mc2_rules::player::{
    PLAYER_ACTION_ACTIVE, PLAYER_COLLISION_HALF_HEIGHT, PLAYER_COLLISION_HALF_WIDTH,
    PLAYER_COLLISION_VERTICAL_OFFSET, PLAYER_DEATH_MARKER_ACTION, PLAYER_DEATH_MARKER_CLASS,
    PLAYER_DEATH_MARKER_MODEL,
};
use crate::campaign::source_record::SourceSlot;
use crate::combat::collision::{CollisionTarget, source_entities_overlap};

use super::projectiles::Level1Projectile;
use super::source_pool::SourceOccupant;
use super::{ENTITY_POOL_SIZE, Level1MissionState};
use crate::campaign::source_record::{SourceEntityAuthority, SourceEntityView};
use crate::house::{HOUSE_CLASS, HOUSE_MODEL};
use crate::renderable_map_chain::{RenderableMapChains, RenderableMapSeed};
use crate::spells::castle::source::{
    CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT, CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH,
    CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET, CASTLE_DEFENSE_ACTION, CASTLE_DEFENSE_CLASS,
    CASTLE_DEFENSE_MODEL, CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT,
    CASTLE_PROJECTILE_COLLISION_HALF_WIDTH, CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET,
};
use crate::spells::possession::{
    POSSESSION_ATTRACTION_COLLISION_HALF_HEIGHT, POSSESSION_ATTRACTION_COLLISION_HALF_WIDTH,
    POSSESSION_ATTRACTION_COLLISION_VERTICAL_OFFSET, POSSESSION_ATTRACTION_LIFE,
    POSSESSION_ATTRACTION_MODEL, POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
    POSSESSION_IMPACT_COLLISION_HALF_WIDTH, POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
    POSSESSION_IMPACT_LIFE, POSSESSION_IMPACT_MODEL, POSSESSION_STRONG_IMPACT_MODEL,
    impact_is_presentational,
};
use std::sync::Arc;

pub(super) fn source_view(
    source_views: &[SourceEntityView],
    source_entity_index: u16,
) -> Option<SourceEntityView> {
    source_views
        .binary_search_by_key(&source_entity_index, |view| view.source_entity_index)
        .ok()
        .map(|index| source_views[index])
}

pub(super) fn replace_source_view(
    source_views: &mut Vec<SourceEntityView>,
    source_entity_index: u16,
    replacement: Option<SourceEntityView>,
) {
    match (
        source_views.binary_search_by_key(&source_entity_index, |view| view.source_entity_index),
        replacement,
    ) {
        (Ok(index), Some(replacement)) => source_views[index] = replacement,
        (Err(index), Some(replacement)) => source_views.insert(index, replacement),
        (Ok(index), None) => {
            source_views.remove(index);
        }
        (Err(_), None) => {}
    }
}

impl Level1MissionState {
    /// Build the ascending turn-start source list by value.
    ///
    /// `imported_live` is supplied by the production host from its
    /// authoritative Goat/house/Villager families. Mission-owned authored and
    /// resident rows replace the generic reset records for the same slot.
    /// Nothing produced here is retained by the mission.
    #[must_use]
    pub fn source_entity_views(
        &self,
        player: &FlightState,
        imported_live: &[SourceEntityView],
    ) -> Vec<SourceEntityView> {
        let mut views = vec![None; ENTITY_POOL_SIZE];
        for record in self.arena.slots.iter().copied().skip(1) {
            if record.active && self.arena.pool.occupant(record.index).is_some() {
                let mut view = SourceEntityView::imported_record(record);
                let index = usize::from(record.index);
                view.source_id = self.arena.ids[index];
                view.life = self.arena.lives[index];
                views[index] = Some(view);
            }
        }
        for view in imported_live.iter().copied() {
            let index = usize::from(view.source_entity_index);
            if index != 0
                && index < ENTITY_POOL_SIZE
                && self.imported_source_slot_is_live(view.source_entity_index)
            {
                views[index] = Some(view);
            }
        }
        let player_index = usize::from(player.entity_index);
        if player_index != 0
            && player_index < ENTITY_POOL_SIZE
            && self.imported_source_slot_is_live(player.entity_index)
        {
            let record = self.arena.slots[player_index];
            views[player_index] = Some(SourceEntityView {
                source_entity_index: player.entity_index,
                source_id: player.entity_index,
                authority: SourceEntityAuthority::Player,
                active: record.active,
                visible: record.control_flags & 0x20 == 0,
                class: record.class,
                model: record.model,
                action: self.player_action,
                phase: player.entity_phase,
                entity_rng: record.entity_rng,
                control_flags: record.control_flags,
                position: player.position,
                max_life: self.player_max_life,
                life: self.player_life,
                pending_damage: self.player_pending_damage,
                pending_attacker: self.player_pending_attacker,
                current_attacker: 0,
                owner_entity_index: player.entity_index,
                target_entity_index: 0,
                linked_entity_index: 0,
                actual_speed: player.actual_speed,
                maximum_speed: 0,
                collision_half_width: PLAYER_COLLISION_HALF_WIDTH,
                collision_half_depth: PLAYER_COLLISION_HALF_WIDTH,
                collision_vertical_offset: PLAYER_COLLISION_VERTICAL_OFFSET,
                collision_half_height: PLAYER_COLLISION_HALF_HEIGHT,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        for actor in &self.actors {
            let index = usize::from(actor.source_entity_index);
            if index == 0 || index >= ENTITY_POOL_SIZE {
                continue;
            }
            views[index] = Some(SourceEntityView {
                source_entity_index: actor.source_entity_index,
                source_id: actor.source_entity_index,
                authority: SourceEntityAuthority::AuthoredActor,
                active: actor.active,
                visible: actor.visible,
                class: actor.class,
                model: actor.model,
                action: actor.action,
                phase: actor.phase,
                entity_rng: actor.entity_rng,
                control_flags: self.arena.slots[index].control_flags,
                position: actor.position,
                max_life: actor.max_life,
                life: actor.life,
                pending_damage: actor.pending_damage,
                pending_attacker: actor.pending_attacker,
                current_attacker: 0,
                owner_entity_index: actor.owner_id.cast_unsigned(),
                target_entity_index: actor.target_entity_index,
                linked_entity_index: actor.linked_entity_index,
                actual_speed: actor.actual_speed,
                maximum_speed: actor.max_speed,
                collision_half_width: actor.collision_half_width,
                collision_half_depth: actor.collision_half_width,
                collision_vertical_offset: actor.collision_vertical_offset,
                collision_half_height: actor.collision_half_height,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        for house in self.authored_houses() {
            let index = usize::from(house.entity_index);
            views[index] = Some(SourceEntityView {
                source_entity_index: house.entity_index,
                source_id: house.source_id,
                authority: SourceEntityAuthority::AuthoredHouse,
                active: house.active,
                visible: house.active,
                class: HOUSE_CLASS,
                model: HOUSE_MODEL,
                action: house.action,
                phase: house.phase,
                entity_rng: house.rng,
                control_flags: house.control_flags,
                position: house.position,
                max_life: house.max_life,
                life: house.life,
                pending_damage: house.pending_damage,
                pending_attacker: house.pending_attacker.cast_unsigned(),
                current_attacker: 0,
                owner_entity_index: house.owner_entity_index,
                target_entity_index: 0,
                linked_entity_index: 0,
                actual_speed: 0,
                maximum_speed: 0,
                collision_half_width: house.collision_half_width,
                collision_half_depth: house.collision_half_depth,
                collision_vertical_offset: house.collision_vertical_offset,
                collision_half_height: house.collision_half_height,
                villager_entry_eligible: house.parameter.produces_villagers(),
                builder_placement_latch: 0,
            });
        }
        for ambient in self.ambient_entities() {
            let index = usize::from(ambient.source_entity_index);
            views[index] = Some(SourceEntityView {
                source_entity_index: ambient.source_entity_index,
                source_id: ambient.source_id,
                authority: SourceEntityAuthority::AuthoredAmbient,
                active: ambient.active,
                visible: ambient.visible(),
                class: ambient.class,
                model: ambient.model,
                action: ambient.action,
                phase: ambient.phase,
                entity_rng: ambient.entity_rng,
                control_flags: ambient.control_flags,
                position: ambient.position,
                max_life: ambient.max_life,
                life: ambient.life,
                pending_damage: 0,
                pending_attacker: 0,
                owner_entity_index: ambient.parent_entity_index,
                current_attacker: 0,
                target_entity_index: 0,
                linked_entity_index: 0,
                actual_speed: ambient.actual_speed,
                maximum_speed: ambient.max_speed,
                collision_half_width: 0,
                collision_half_depth: 0,
                collision_vertical_offset: 0,
                collision_half_height: 0,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        for resident in self.dynamic_residents() {
            let index = usize::from(resident.source_entity_index);
            views[index] = Some(SourceEntityView {
                source_entity_index: resident.source_entity_index,
                source_id: resident.source_id,
                authority: SourceEntityAuthority::DynamicResident,
                active: resident.active,
                visible: resident.visible,
                class: resident.class,
                model: resident.model,
                action: resident.action,
                phase: resident.phase,
                entity_rng: resident.entity_rng,
                control_flags: self.arena.slots[index].control_flags,
                position: resident.position,
                max_life: resident.max_life,
                life: resident.life,
                pending_damage: resident.pending_damage,
                pending_attacker: resident.pending_attacker,
                current_attacker: resident.current_attacker,
                owner_entity_index: resident.owner_entity_index,
                target_entity_index: resident.target_entity_index,
                linked_entity_index: resident.linked_entity_index,
                actual_speed: resident.actual_speed,
                maximum_speed: resident.maximum_speed,
                collision_half_width: resident.collision_half_width,
                collision_half_depth: resident.collision_half_width,
                collision_vertical_offset: resident.collision_vertical_offset,
                collision_half_height: resident.collision_half_height,
                villager_entry_eligible: false,
                builder_placement_latch: resident.builder_placement_latch,
            });
        }
        if self.castle_exists
            && let Some(view) = views[usize::from(self.castle_source_entity_index)].as_mut()
        {
            view.linked_entity_index = self.castle_association_owner_entity_index;
        }
        for controller in self
            .castle_defense_controllers
            .iter()
            .filter(|controller| controller.active)
        {
            let index = usize::from(controller.source_entity_index);
            views[index] = Some(SourceEntityView {
                source_entity_index: controller.source_entity_index,
                source_id: controller.owner_entity_index,
                authority: SourceEntityAuthority::AuthoredAmbient,
                active: true,
                visible: true,
                class: CASTLE_DEFENSE_CLASS,
                model: CASTLE_DEFENSE_MODEL,
                action: CASTLE_DEFENSE_ACTION,
                phase: self.arena.slots[index].phase,
                entity_rng: controller.entity_rng,
                control_flags: self.arena.slots[index].control_flags,
                position: controller.position,
                max_life: controller.max_life,
                life: controller.life,
                pending_damage: 0,
                pending_attacker: 0,
                owner_entity_index: controller.owner_entity_index,
                current_attacker: 0,
                target_entity_index: controller.target_entity_index,
                linked_entity_index: 0,
                actual_speed: 0,
                maximum_speed: 0,
                collision_half_width: 0,
                collision_half_depth: 0,
                collision_vertical_offset: 0,
                collision_half_height: 0,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        for shot in self.castle_defense_shots.iter().filter(|shot| shot.active) {
            let index = usize::from(shot.source_entity_index);
            views[index] = Some(SourceEntityView {
                source_entity_index: shot.source_entity_index,
                source_id: shot.owner_entity_index,
                authority: SourceEntityAuthority::ImportedRecord,
                active: true,
                visible: true,
                class: shot.entity_class,
                model: shot.entity_model,
                action: shot.entity_action,
                phase: self.arena.slots[index].phase,
                entity_rng: self.arena.slots[index].entity_rng,
                control_flags: self.arena.slots[index].control_flags,
                position: shot.position,
                max_life: i32::from(shot.source_life_ticks),
                life: i32::from(shot.source_life_ticks),
                pending_damage: 0,
                pending_attacker: 0,
                owner_entity_index: shot.owner_entity_index,
                current_attacker: 0,
                target_entity_index: shot.target_entity_index,
                linked_entity_index: 0,
                actual_speed: shot.speed,
                maximum_speed: 0,
                collision_half_width: 0,
                collision_half_depth: 0,
                collision_vertical_offset: 0,
                collision_half_height: 0,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        for construction in self
            .castle_construction
            .iter()
            .chain(self.house_completion_constructions.iter())
            .filter(|construction| construction.active)
        {
            let index = usize::from(construction.source_entity_index);
            let record = self.arena.slots[index];
            views[index] = Some(SourceEntityView {
                source_entity_index: construction.source_entity_index,
                source_id: self.arena.ids[index],
                authority: SourceEntityAuthority::AuthoredAmbient,
                active: true,
                visible: true,
                class: record.class,
                model: record.model,
                action: record.action,
                phase: record.phase,
                entity_rng: record.entity_rng,
                control_flags: construction.control_flags,
                position: construction.position,
                max_life: construction.max_life,
                life: construction.life,
                pending_damage: 0,
                pending_attacker: 0,
                owner_entity_index: construction.owner_entity_index,
                current_attacker: 0,
                target_entity_index: 0,
                linked_entity_index: construction.parent_entity_index,
                actual_speed: 0,
                maximum_speed: 0,
                collision_half_width: construction.collision_half_width,
                collision_half_depth: construction.collision_half_depth,
                collision_vertical_offset: 0,
                collision_half_height: 0,
                villager_entry_eligible: false,
                builder_placement_latch: 0,
            });
        }
        // Protected reward spheres carry their live source life and fade
        // state in the sphere itself, including before their first visit.
        for sphere in &self.mana_spheres {
            if sphere.control_flags & crate::world::mana::MANA_SPHERE_TARGET_SUPPRESSION_BIT == 0 {
                continue;
            }
            let index = usize::from(sphere.source_entity_index);
            if let Some(view) = views.get(index).copied().flatten() {
                views[index] = self.current_mana_sphere_source_entity_view(
                    sphere.source_entity_index, sphere.id, view,
                );
            }
        }
        views.into_iter().flatten().collect()
    }

    pub(super) fn current_player_source_entity_view(
        &self,
        player: &FlightState,
        mut view: SourceEntityView,
    ) -> SourceEntityView {
        view.source_id = player.entity_index;
        view.authority = SourceEntityAuthority::Player;
        view.active = self.arena.slots[usize::from(player.entity_index)].active;
        view.visible = self.arena.slots[usize::from(player.entity_index)].control_flags & 0x20 == 0;
        view.class = 3;
        view.model = 0;
        view.action = self.player_action;
        view.phase = player.entity_phase;
        view.position = player.position;
        view.max_life = self.player_max_life;
        view.life = self.player_life;
        view.pending_damage = self.player_pending_damage;
        view.pending_attacker = self.player_pending_attacker;
        view.current_attacker = 0;
        view.owner_entity_index = player.entity_index;
        view.target_entity_index = 0;
        view.linked_entity_index = 0;
        view.actual_speed = player.actual_speed;
        view.maximum_speed = 0;
        view.collision_half_width = PLAYER_COLLISION_HALF_WIDTH;
        view.collision_half_depth = PLAYER_COLLISION_HALF_WIDTH;
        view.collision_vertical_offset = PLAYER_COLLISION_VERTICAL_OFFSET;
        view.collision_half_height = PLAYER_COLLISION_HALF_HEIGHT;
        view.villager_entry_eligible = false;
        view.builder_placement_latch = 0;
        view
    }

    pub(super) fn current_authored_source_entity_view(
        &self,
        source_entity_index: u16,
        record: SourceSlot,
        mut view: SourceEntityView,
    ) -> SourceEntityView {
        let index = usize::from(source_entity_index);
        if let Some(actor) = self
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == source_entity_index)
        {
            view.source_id = actor.source_entity_index;
            view.authority = SourceEntityAuthority::AuthoredActor;
            view.active = actor.active;
            view.visible = actor.visible;
            view.class = actor.class;
            view.model = actor.model;
            view.action = actor.action;
            view.phase = actor.phase;
            view.entity_rng = actor.entity_rng;
            view.control_flags = record.control_flags;
            view.position = actor.position;
            view.max_life = actor.max_life;
            view.life = actor.life;
            view.pending_damage = actor.pending_damage;
            view.pending_attacker = actor.pending_attacker;
            view.current_attacker = 0;
            view.owner_entity_index = actor.owner_id.cast_unsigned();
            view.target_entity_index = actor.target_entity_index;
            view.linked_entity_index = actor.linked_entity_index;
            view.actual_speed = actor.actual_speed;
            view.maximum_speed = actor.max_speed;
            view.collision_half_width = actor.collision_half_width;
            view.collision_half_depth = actor.collision_half_width;
            view.collision_vertical_offset = actor.collision_vertical_offset;
            view.collision_half_height = actor.collision_half_height;
        } else if let Some(house) = self.authored_houses[index] {
            view.source_id = house.source_id;
            view.authority = SourceEntityAuthority::AuthoredHouse;
            view.active = house.active;
            view.visible = house.active;
            view.class = HOUSE_CLASS;
            view.model = HOUSE_MODEL;
            view.action = house.action;
            view.phase = house.phase;
            view.entity_rng = house.rng;
            view.control_flags = house.control_flags;
            view.position = house.position;
            view.max_life = house.max_life;
            view.life = house.life;
            view.pending_damage = house.pending_damage;
            view.pending_attacker = house.pending_attacker.cast_unsigned();
            view.owner_entity_index = house.owner_entity_index;
            view.target_entity_index = 0;
            view.linked_entity_index = 0;
            view.actual_speed = 0;
            view.maximum_speed = 0;
            view.collision_half_width = house.collision_half_width;
            view.collision_half_depth = house.collision_half_depth;
            view.collision_vertical_offset = house.collision_vertical_offset;
            view.collision_half_height = house.collision_half_height;
            view.villager_entry_eligible = house.parameter.produces_villagers();
        } else if let Some(ambient) = self.ambient_entities[index] {
            view.source_id = ambient.source_id;
            view.authority = SourceEntityAuthority::AuthoredAmbient;
            view.active = ambient.active;
            view.visible = ambient.visible();
            view.class = ambient.class;
            view.model = ambient.model;
            view.action = ambient.action;
            view.phase = ambient.phase;
            view.entity_rng = ambient.entity_rng;
            view.control_flags = ambient.control_flags;
            view.position = ambient.position;
            view.max_life = ambient.max_life;
            view.life = ambient.life;
            view.owner_entity_index = ambient.parent_entity_index;
            view.actual_speed = ambient.actual_speed;
            view.maximum_speed = ambient.max_speed;
        }
        view
    }

    pub(super) fn current_resident_source_entity_view(
        &self,
        source_entity_index: u16,
        record: SourceSlot,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let resident = self.dynamic_residents[usize::from(source_entity_index)]?;
        view.source_id = resident.source_id;
        view.authority = SourceEntityAuthority::DynamicResident;
        view.active = resident.active;
        view.visible = resident.visible;
        view.class = resident.class;
        view.model = resident.model;
        view.action = resident.action;
        view.phase = resident.phase;
        view.entity_rng = resident.entity_rng;
        view.control_flags = record.control_flags;
        view.position = resident.position;
        view.max_life = resident.max_life;
        view.life = resident.life;
        view.pending_damage = resident.pending_damage;
        view.pending_attacker = resident.pending_attacker;
        view.current_attacker = resident.current_attacker;
        view.owner_entity_index = resident.owner_entity_index;
        view.target_entity_index = resident.target_entity_index;
        view.linked_entity_index = resident.linked_entity_index;
        view.actual_speed = resident.actual_speed;
        view.maximum_speed = resident.maximum_speed;
        view.collision_half_width = resident.collision_half_width;
        view.collision_half_depth = resident.collision_half_width;
        view.collision_vertical_offset = resident.collision_vertical_offset;
        view.collision_half_height = resident.collision_half_height;
        view.builder_placement_latch = resident.builder_placement_latch;
        Some(view)
    }

    pub(super) fn current_projectile_source_entity_view(
        &self,
        source_entity_index: u16,
        occupant: SourceOccupant,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let projectile = self.projectiles.iter().copied().find(|projectile| {
            projectile.source_entity_index() == source_entity_index
                && projectile.source_occupant() == occupant
        })?;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = projectile.active();
        view.visible = projectile.active();
        view.position = projectile.position();
        match projectile {
            Level1Projectile::PlayerFireball(projectile) => {
                view.owner_entity_index = projectile.owner_entity_index;
                view.target_entity_index = projectile.target_entity_index;
                view.actual_speed = projectile.speed;
                view.life = i32::from(projectile.life_ticks);
            }
            Level1Projectile::ArcherArrow(projectile) => {
                view.owner_entity_index = projectile.owner_entity_index;
                view.target_entity_index = projectile.target_entity_index;
                view.actual_speed = projectile.speed;
                view.life = i32::from(projectile.life_ticks);
            }
            Level1Projectile::FireflyFireball(projectile) => {
                view.owner_entity_index = projectile.owner_entity_index;
                view.target_entity_index = projectile.target_entity_index;
                view.actual_speed = projectile.speed;
                view.life = i32::from(projectile.life_ticks);
            }
            Level1Projectile::CastleBuild(projectile) => {
                view.owner_entity_index = projectile.owner_entity_index;
                view.target_entity_index = projectile.association_target_entity_index;
                view.actual_speed = projectile.speed;
                view.life = i32::from(projectile.life_ticks);
                view.collision_half_width = CASTLE_PROJECTILE_COLLISION_HALF_WIDTH;
                view.collision_half_depth = CASTLE_PROJECTILE_COLLISION_HALF_WIDTH;
                view.collision_vertical_offset = CASTLE_PROJECTILE_COLLISION_VERTICAL_OFFSET;
                view.collision_half_height = CASTLE_PROJECTILE_COLLISION_HALF_HEIGHT;
            }
            Level1Projectile::Possession(projectile) => {
                view.owner_entity_index = projectile.owner_entity_index;
                view.target_entity_index = projectile.target_entity_index;
                view.actual_speed = projectile.speed;
                view.life = i32::from(projectile.life_ticks);
            }
        }
        Some(view)
    }

    pub(super) fn current_mana_sphere_source_entity_view(
        &self,
        source_entity_index: u16,
        id: u32,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let sphere =
            self.mana_spheres.iter().copied().find(|sphere| {
                sphere.id == id && sphere.source_entity_index == source_entity_index
            })?;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = sphere.active;
        view.visible = sphere.active && !sphere.pending_delete;
        view.position = sphere.position;
        view.control_flags = sphere.control_flags;
        view.action = sphere.action;
        if sphere.control_flags & crate::world::mana::MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0 {
            view.max_life = sphere.max_life;
            view.life = sphere.life;
        } else {
            view.life = sphere.mana;
        }
        view.pending_damage = sphere.ordinary_damage_payload;
        view.pending_attacker = sphere.ordinary_damage_owner;
        view.owner_entity_index = sphere.owner_entity_index;
        view.target_entity_index = u16::try_from(sphere.assigned_carrier_id).unwrap_or_default();
        Some(view)
    }

    pub(super) fn current_mana_carrier_source_entity_view(
        &self,
        source_entity_index: u16,
        id: u32,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let carrier = self.mana_carrier.filter(|carrier| {
            carrier.id == id && carrier.source_entity_index == source_entity_index
        })?;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = carrier.active;
        view.visible = carrier.active;
        view.position = carrier.position;
        view.max_life = carrier.max_life;
        view.life = carrier.life;
        view.pending_damage = carrier.pending_damage;
        view.pending_attacker = carrier.pending_attacker_entity_index;
        view.owner_entity_index = carrier.owner_entity_index;
        view.target_entity_index = u16::try_from(carrier.target_sphere_id).unwrap_or_default();
        view.actual_speed = carrier.speed;
        Some(view)
    }

    pub(super) fn current_player_death_marker_source_entity_view(
        &self,
        source_entity_index: u16,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let marker = self
            .player_death_marker
            .filter(|marker| marker.source_entity_index == source_entity_index && marker.active)?;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = true;
        view.visible = true;
        view.class = PLAYER_DEATH_MARKER_CLASS;
        view.model = PLAYER_DEATH_MARKER_MODEL;
        view.action = PLAYER_DEATH_MARKER_ACTION;
        view.phase = marker.dispatch_phase;
        view.position = marker.position;
        view.max_life = marker.max_life;
        view.life = marker.life;
        view.owner_entity_index = 0;
        Some(view)
    }

    pub(super) fn current_death_burst_source_entity_view(
        &self,
        source_entity_index: u16,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let burst = self
            .death_bursts
            .iter()
            .find(|burst| burst.source_entity_index == source_entity_index && burst.active)?;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = true;
        view.visible = true;
        view.class = DEATH_BURST_CLASS;
        view.model = DEATH_BURST_MODEL;
        view.action = DEATH_BURST_ACTION;
        view.position = burst.position;
        view.max_life = burst.max_life;
        view.life = i32::from(burst.life_ticks);
        view.control_flags = burst.control_flags;
        Some(view)
    }

    pub(super) fn current_castle_source_entity_view(
        &self,
        source_entity_index: u16,
        occupant: SourceOccupant,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        match occupant {
            SourceOccupant::CastleRoot(_) => {
                view.authority = SourceEntityAuthority::AuthoredHouse;
                view.active = self.castle_exists;
                view.visible = self.castle_exists;
                view.position = self.castle_position;
                view.max_life = self.castle_max_life;
                view.life = self.castle_life;
                view.pending_damage = self.castle_pending_damage;
                view.pending_attacker = self.castle_pending_attacker;
                view.owner_entity_index = self.castle_owner_entity_index;
                view.linked_entity_index = self.castle_association_owner_entity_index;
            }
            SourceOccupant::CastleConstruction(id) => {
                let construction =
                    self.castle_construction
                        .filter(|construction| {
                            construction.id == id
                                && construction.source_entity_index == source_entity_index
                        })
                        .or_else(|| {
                            self.house_completion_constructions.iter().copied().find(
                                |construction| {
                                    construction.id == id
                                        && construction.source_entity_index == source_entity_index
                                },
                            )
                        })?;
                view.authority = SourceEntityAuthority::AuthoredAmbient;
                view.active = construction.active;
                view.visible = construction.active;
                view.position = construction.position;
                view.owner_entity_index = construction.owner_entity_index;
                view.max_life = construction.max_life;
                view.life = construction.life;
                view.control_flags = construction.control_flags;
                view.collision_half_width = construction.collision_half_width;
                view.collision_half_depth = construction.collision_half_depth;
            }
            SourceOccupant::CastleDefense(id) => {
                let controller =
                    self.castle_defense_controllers
                        .iter()
                        .copied()
                        .find(|controller| {
                            controller.id == id
                                && controller.source_entity_index == source_entity_index
                        })?;
                view.source_id = controller.owner_entity_index;
                view.authority = SourceEntityAuthority::AuthoredAmbient;
                view.active = controller.active;
                view.visible = controller.active;
                view.position = controller.position;
                view.max_life = controller.max_life;
                view.life = controller.life;
                view.entity_rng = controller.entity_rng;
                view.owner_entity_index = controller.owner_entity_index;
                view.target_entity_index = controller.target_entity_index;
            }
            SourceOccupant::CastleDefenseShot(id) => {
                let shot = self.castle_defense_shots.iter().copied().find(|shot| {
                    shot.id == id && shot.source_entity_index == source_entity_index
                })?;
                view.source_id = shot.owner_entity_index;
                view.authority = SourceEntityAuthority::AuthoredAmbient;
                view.active = shot.active;
                view.visible = shot.active;
                view.position = shot.position;
                view.class = shot.entity_class;
                view.model = shot.entity_model;
                view.action = shot.entity_action;
                view.max_life = i32::from(shot.source_life_ticks);
                view.life = i32::from(shot.source_life_ticks);
                view.actual_speed = shot.speed;
                view.owner_entity_index = shot.owner_entity_index;
                view.target_entity_index = shot.target_entity_index;
            }
            SourceOccupant::CastleAssociation(id) => {
                let association = self
                    .castle_associations
                    .iter()
                    .copied()
                    .find(|association| {
                        association.id == id
                            && association.source_entity_index == source_entity_index
                    })?;
                view.authority = SourceEntityAuthority::AuthoredAmbient;
                view.active = association.active;
                view.visible = association.active;
                view.position = association.position;
                view.life = i32::from(association.life);
                view.owner_entity_index = association.owner_entity_index;
                view.collision_half_width = CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH;
                view.collision_half_depth = CASTLE_ASSOCIATION_COLLISION_HALF_WIDTH;
                view.collision_vertical_offset = CASTLE_ASSOCIATION_COLLISION_VERTICAL_OFFSET;
                view.collision_half_height = CASTLE_ASSOCIATION_COLLISION_HALF_HEIGHT;
            }
            _ => unreachable!("castle view helper called for non-castle occupant"),
        }
        Some(view)
    }

    pub(super) fn current_multipart_source_entity_view(
        &self,
        source_entity_index: u16,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let segment = self
            .multipart_segments
            .iter()
            .copied()
            .find(|segment| segment.source_entity_index == source_entity_index)?;
        view.authority = SourceEntityAuthority::AuthoredActor;
        view.active = segment.active;
        view.visible = segment.visible;
        view.class = segment.class;
        view.model = segment.model;
        view.action = segment.action;
        view.phase = segment.phase;
        view.position = segment.position;
        view.life = segment.life;
        view.pending_damage = segment.pending_damage;
        view.pending_attacker = segment.pending_attacker;
        view.owner_entity_index = segment.owner_id.cast_unsigned();
        view.linked_entity_index = segment.predecessor_source_entity_index;
        view.collision_half_width = segment.collision_half_width;
        view.collision_half_depth = segment.collision_half_width;
        view.collision_half_height = segment.collision_half_height;
        Some(view)
    }

    pub(super) fn current_conditional_effect_source_entity_view(
        &self,
        source_entity_index: u16,
        occupant: SourceOccupant,
        mut view: SourceEntityView,
    ) -> Option<SourceEntityView> {
        let impact = self.impacts.iter().copied().find(|impact| {
            impact.source_entity_index == source_entity_index
                && impact.source_occupant() == occupant
        })?;
        view.source_id = impact.owner_entity_index;
        view.authority = SourceEntityAuthority::AuthoredAmbient;
        view.active = impact.active;
        view.visible = impact.active && impact_is_presentational(impact.model);
        view.position = impact.position;
        view.life = i32::from(impact.life_ticks);
        view.entity_rng = impact.entity_rng;
        view.owner_entity_index = impact.owner_entity_index;
        view.phase = u8::try_from(impact.phase & u32::from(u8::MAX))
            .expect("masked conditional-effect phase fits u8");
        view.max_life = match impact.model {
            GROUND_FIRE_MODEL => i32::from(GROUND_FIRE_CONSTRUCTOR_LIFE),
            POSSESSION_ATTRACTION_MODEL => i32::from(POSSESSION_ATTRACTION_LIFE),
            POSSESSION_IMPACT_MODEL | POSSESSION_STRONG_IMPACT_MODEL => {
                i32::from(POSSESSION_IMPACT_LIFE)
            }
            _ => unreachable!("conditional effect view uses a PLAN-25 model"),
        };
        if impact.model == POSSESSION_ATTRACTION_MODEL {
            view.actual_speed = impact.vertical_velocity;
        }
        (
            view.collision_half_width,
            view.collision_vertical_offset,
            view.collision_half_height,
        ) = match impact.model {
            GROUND_FIRE_MODEL => (
                GROUND_FIRE_COLLISION_HALF_WIDTH,
                GROUND_FIRE_COLLISION_VERTICAL_OFFSET,
                GROUND_FIRE_COLLISION_HALF_HEIGHT,
            ),
            POSSESSION_ATTRACTION_MODEL => (
                POSSESSION_ATTRACTION_COLLISION_HALF_WIDTH,
                POSSESSION_ATTRACTION_COLLISION_VERTICAL_OFFSET,
                POSSESSION_ATTRACTION_COLLISION_HALF_HEIGHT,
            ),
            POSSESSION_IMPACT_MODEL | POSSESSION_STRONG_IMPACT_MODEL => (
                POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
            ),
            _ => unreachable!("conditional effect view uses a PLAN-25 model"),
        };
        view.collision_half_depth = view.collision_half_width;
        Some(view)
    }

    pub(super) fn current_source_entity_view(
        &self,
        player: &FlightState,
        source_entity_index: u16,
        imported_fallback: Option<SourceEntityView>,
    ) -> Option<SourceEntityView> {
        let index = usize::from(source_entity_index);
        let record = *self.arena.slots.get(index)?;
        if source_entity_index == 0 {
            return None;
        }

        let view = imported_fallback
            .filter(|fallback| fallback.source_entity_index == source_entity_index)
            .unwrap_or_else(|| SourceEntityView::imported_record(record));
        if player.entity_index == source_entity_index {
            return Some(self.current_player_source_entity_view(player, view));
        }
        if self
            .released_spell_holders
            .iter()
            .flatten()
            .any(|released| released.source_entity_index == source_entity_index)
            && self
                .actors
                .iter()
                .any(|actor| actor.source_entity_index == source_entity_index)
        {
            return Some(self.current_authored_source_entity_view(
                source_entity_index,
                record,
                view,
            ));
        }
        if self.arena.pool.occupant(source_entity_index) == Some(SourceOccupant::ImportedLive) {
            return imported_fallback;
        }
        if !record.active {
            return None;
        }
        let occupant = self.arena.pool.occupant(source_entity_index)?;

        match occupant {
            SourceOccupant::Authored(_) | SourceOccupant::SpellPickup { .. } => {
                Some(self.current_authored_source_entity_view(source_entity_index, record, view))
            }
            SourceOccupant::Resident { .. } => {
                self.current_resident_source_entity_view(source_entity_index, record, view)
            }
            SourceOccupant::PlayerFireball(_)
            | SourceOccupant::ArcherArrow(_)
            | SourceOccupant::FireflyFireball(_)
            | SourceOccupant::CastleBuild(_)
            | SourceOccupant::Possession(_) => {
                self.current_projectile_source_entity_view(source_entity_index, occupant, view)
            }
            SourceOccupant::ManaSphere(id) => {
                self.current_mana_sphere_source_entity_view(source_entity_index, id, view)
            }
            SourceOccupant::ManaCarrier(id) => {
                self.current_mana_carrier_source_entity_view(source_entity_index, id, view)
            }
            SourceOccupant::PlayerDeathMarker(_) => {
                self.current_player_death_marker_source_entity_view(source_entity_index, view)
            }
            SourceOccupant::DeathBurst(_) => {
                self.current_death_burst_source_entity_view(source_entity_index, view)
            }
            SourceOccupant::CastleRoot(_)
            | SourceOccupant::CastleConstruction(_)
            | SourceOccupant::CastleDefense(_)
            | SourceOccupant::CastleDefenseShot(_)
            | SourceOccupant::CastleAssociation(_) => {
                self.current_castle_source_entity_view(source_entity_index, occupant, view)
            }
            SourceOccupant::MultipartSegment(_) => {
                self.current_multipart_source_entity_view(source_entity_index, view)
            }
            SourceOccupant::GroundFire(_)
            | SourceOccupant::PossessionImpact(_)
            | SourceOccupant::PossessionAttraction(_)
            | SourceOccupant::StrongPossessionImpact(_) => self
                .current_conditional_effect_source_entity_view(source_entity_index, occupant, view),
            SourceOccupant::ImportedLive
            | SourceOccupant::Reserved
            | SourceOccupant::FireballImpact(_)
            | SourceOccupant::WaterSplash(_)
            | SourceOccupant::SpeedTrail(_)
            | SourceOccupant::CheckpointSmoke(_)
            | SourceOccupant::Ambient(_) => {
                // These rows are not seeker-list members. Their exact source
                // record remains the authoritative fallback until the owning
                // effect family is dispatched and reclaimed.
                Some(view)
            }
        }
    }

    pub(super) fn complete_turn_start_source_views(
        &self,
        imported_live: &[SourceEntityView],
    ) -> Vec<SourceEntityView> {
        let mut imported_by_slot = vec![None; ENTITY_POOL_SIZE];
        for imported in imported_live.iter().copied() {
            let index = usize::from(imported.source_entity_index);
            if index != 0
                && index < ENTITY_POOL_SIZE
                && self.imported_source_slot_is_live(imported.source_entity_index)
            {
                imported_by_slot[index] = Some(imported);
            }
        }
        let mut views = (1..ENTITY_POOL_SIZE)
            .filter_map(|index| {
                let source_entity_index =
                    u16::try_from(index).expect("Level 1 source cursor fits u16");
                let fallback = imported_by_slot[index].or_else(|| {
                    let record = self.arena.slots[index];
                    (record.active && self.arena.pool.occupant(source_entity_index).is_some()).then(
                        || {
                            let mut view = SourceEntityView::imported_record(record);
                            view.source_id = self.arena.ids[index];
                            view.life = self.arena.lives[index];
                            view
                        },
                    )
                });
                fallback.and_then(|fallback| {
                    self.current_source_entity_view(
                        &FlightState::default(),
                        source_entity_index,
                        Some(fallback),
                    )
                })
            })
            .collect::<Vec<_>>();
        for construction in self
            .castle_construction
            .iter()
            .chain(self.house_completion_constructions.iter())
            .filter(|construction| construction.active)
        {
            let index = usize::from(construction.source_entity_index);
            let Some(record) = self.arena.slots.get(index).copied() else {
                continue;
            };
            let mut view = SourceEntityView::imported_record(record);
            view.source_id = self.arena.ids[index];
            view.authority = SourceEntityAuthority::AuthoredAmbient;
            view.active = true;
            view.visible = true;
            view.position = construction.position;
            view.max_life = construction.max_life;
            view.life = construction.life;
            view.control_flags = construction.control_flags;
            view.owner_entity_index = construction.owner_entity_index;
            view.collision_half_width = construction.collision_half_width;
            view.collision_half_depth = construction.collision_half_depth;
            replace_source_view(&mut views, construction.source_entity_index, Some(view));
        }
        views
    }

    pub(super) fn refresh_targeting_source_view(
        &mut self,
        player: &FlightState,
        source_entity_index: u16,
        imported_fallback: Option<SourceEntityView>,
    ) {
        let current =
            self.current_source_entity_view(player, source_entity_index, imported_fallback);
        replace_source_view(
            Arc::make_mut(&mut self.targeting_source_views),
            source_entity_index,
            current,
        );
        self.targeting_row_refreshes_this_turn =
            self.targeting_row_refreshes_this_turn.saturating_add(1);
    }

    /// Refresh one already-addressed source row without changing any frozen
    /// seeker-list membership or traversal order.
    pub fn refresh_source_turn_entity(
        &mut self,
        player: &FlightState,
        source_entity_index: u16,
        imported_current: Option<SourceEntityView>,
    ) {
        if self.targeting_imported_lists_sampled {
            self.refresh_targeting_source_view(player, source_entity_index, imported_current);
        }
    }

    pub(super) fn resolved_targeting_source_view(
        &self,
        source_entity_index: u16,
    ) -> Option<SourceEntityView> {
        let fallback = source_view(self.targeting_source_views.as_ref(), source_entity_index);
        if fallback.is_some_and(|view| {
            matches!(
                view.authority,
                SourceEntityAuthority::Player
                    | SourceEntityAuthority::LiveGoat
                    | SourceEntityAuthority::LiveHouse
                    | SourceEntityAuthority::LiveVillager
            )
        }) {
            return fallback;
        }
        self.current_source_entity_view(&FlightState::default(), source_entity_index, fallback)
    }

    #[must_use]
    pub const fn targeting_dispatch_diagnostics(&self) -> (u8, u16) {
        (
            self.targeting_snapshot_builds_this_turn,
            self.targeting_row_refreshes_this_turn,
        )
    }

    #[must_use]
    pub fn resident_projection_is_linked(&self, source_entity_index: u16) -> bool {
        self.dynamic_residents[usize::from(source_entity_index)].is_some_and(|resident| {
            self.arena
                .map_chains
                .entity_chain(
                    resident.position.x.to_be_bytes()[0],
                    resident.position.y.to_be_bytes()[0],
                )
                .contains(&source_entity_index)
        })
    }

    pub fn set_external_collision_targets(
        &mut self,
        targets: impl IntoIterator<Item = CollisionTarget>,
    ) {
        self.external_collision_targets.clear();
        self.external_collision_targets.extend(targets);
    }

    /// Install the current remc2 terrain-cell chains before source dispatch.
    ///
    /// The owner-data native session updates this projection after each source
    /// entity moves, then passes it back before the next entity acts. This
    /// makes projectile collision choose the same first eligible map-chain
    /// row as `sub_10780` and `sub_108B0`.
    pub fn set_source_map_chains(&mut self, map_chains: RenderableMapChains) {
        self.arena.map_chains = map_chains;
    }

    /// Install the unfiltered reset map topology before the first source turn.
    /// Later gameplay updates may mutate it entity-by-entity, but presentation
    /// snapshots must not replace it wholesale.
    pub fn set_reset_source_map_chains(&mut self, map_chains: RenderableMapChains) {
        self.arena.map_chains = map_chains;
    }

    #[must_use]
    pub const fn source_map_chains(&self) -> &RenderableMapChains {
        &self.arena.map_chains
    }

    pub fn sync_source_map_entity(&mut self, seed: RenderableMapSeed) -> Result<(), String> {
        self.arena.map_chains.sync_entity(seed)
    }

    #[must_use]
    pub fn possession_collision_targets(&self) -> &[CollisionTarget] {
        &self.initial_possession_targets
    }

    /// Apply remc2 action 6 (`AddDolmen02_02_65080`) for one source slot.
    ///
    /// The dolmen acts before the local player in the Level 1 source arena,
    /// latching the player status bit that selects the high recharge rates at
    /// the end of the player's subsequent action.
    pub fn step_dolmen_source_slot(
        &mut self,
        player: &FlightState,
        source_slot: u16,
        dolmen: CollisionTarget,
    ) {
        if source_slot != dolmen.entity_index
            || !dolmen.active
            || self.player_action != PLAYER_ACTION_ACTIVE
        {
            return;
        }
        if source_entities_overlap(
            player.position,
            PLAYER_COLLISION_HALF_WIDTH,
            PLAYER_COLLISION_VERTICAL_OFFSET,
            PLAYER_COLLISION_HALF_HEIGHT,
            dolmen.position,
            dolmen.collision_half_width,
            dolmen.collision_vertical_offset,
            dolmen.collision_half_height,
        ) {
            self.dolmen_recharge_contact = true;
        }
    }

    pub fn update_external_collision_target(&mut self, target: CollisionTarget) {
        if let Some(existing) = self
            .external_collision_targets
            .iter_mut()
            .find(|existing| existing.entity_index == target.entity_index)
        {
            *existing = target;
        } else {
            self.external_collision_targets.push(target);
        }
    }
}
