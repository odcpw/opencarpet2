//! Opening mission house construction and resident integration.

use crate::campaign::mc2_rules::player::PLAYER_SURVIVED_FEEDBACK;
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, SourceSlot};
use crate::combat::collision::{
    CollisionTarget, SourceCollisionTarget, source_entities_overlap_xy,
};
use crate::{FlightState, FlightWorld, Position, SourceAudioCallTag, mark_source_audio_call};

use super::events::Level1MissionEvent;
use super::source_pool::{
    BuilderHouseAllocationRollback, SourceOccupant, bind_dynamic_source_record,
};
use super::state_hash::Level1Fnv1a64;
#[cfg(test)]
use crate::campaign::source_rng::GlobalRngSite;
#[cfg(test)]
use super::turn::GlobalRngTraceEntry;
use super::{
    ENTITY_POOL_SIZE, Level1MissionState, RESIDENT_ARCHER_OBSERVATION,
    RESIDENT_BUILDER_OBSERVATION, RESIDENT_TRADER_OBSERVATION, RESIDENT_VILLAGER_OBSERVATION,
    next_rng16,
};
use crate::house::{
    HOUSE_CLASS, HOUSE_MODEL, HOUSE_TERRAIN_TO_LIVE_ACTION, HouseParameter, HouseState,
};
use crate::native_world::creatures::settlements;
use crate::native_world::creatures::settlements::{
    BUILDER_BUILD_SOUND, BUILDER_KILL_ACTION, BUILDER_MODEL, BuilderBuildingSpec,
    DynamicResidentKind, DynamicResidentState, TRADER_FREE_ACTION, TRADER_INITIAL_ACTION,
    TRADER_KILL_ACTION, TRADER_MODEL, TRADER_STAGED_ACTION, builder_house_position,
};
#[cfg(test)]
use crate::native_world::creatures::settlements::{
    BuilderPlacementBlocker, builder_placement_blocker_in_routes,
};
use crate::renderable_map_chain::RenderableMapSeed;
use crate::spells::castle::source::{
    CastleBuildFootprint, CastleConstruction, CastlePlacementBlocker, castle_shift_for_tiles,
};
use crate::spells::possession::{
    POSSESSED_BUILDING_BASE_TMAP, POSSESSED_BUILDING_LOGICAL_HEIGHT,
    POSSESSED_BUILDING_RENDER_INDEX, POSSESSED_BUILDING_RENDER_MODE,
};
use crate::villager::{VillagerDeathRequest, VillagerFamily, VillagerStepEffect};
use crate::{
    campaign::source_record::{SourceEntityAuthority, SourceEntityView},
    level1_mission::actors::Level1PossessedBuilding,
    world::settlement::{
        HouseConstructionSourceEffect, HouseDemolitionCommitEvent, HouseResidentRequest,
        SettlementEffect,
    },
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct BuilderHouseConstruction {
    constructor: HouseState,
    initialized: HouseState,
}

pub(super) const fn house_construction_kills_class_5(model: u8) -> bool {
    // Pinned remc2 declares actionIndex as uint8_t, so the model-25
    // comparison against signed -56 is always unequal after C++ promotion.
    !matches!(model, 6 | 8 | 10 | 16 | 22 | 23 | 27)
}

#[cfg(test)]
pub(super) fn builder_placement_blocker(
    source_views: &[SourceEntityView],
    candidate: Position,
    extent_x: i16,
    extent_y: i16,
) -> Option<BuilderPlacementBlocker> {
    let lists = Level1MissionState::targeting_source_lists_from_views(source_views);
    let building_source_order = lists.class_10_buildings().collect::<Vec<_>>();
    builder_placement_blocker_in_routes(
        source_views,
        &building_source_order,
        candidate,
        extent_x,
        extent_y,
    )
}

impl Level1MissionState {
    pub(crate) fn apply_local_source_effect(
        &mut self,
        effect: SettlementEffect,
    ) -> Result<Option<RenderableMapSeed>, String> {
        match effect {
            SettlementEffect::SyncResidentProjection {
                source_entity_index,
                position,
                active,
            } => {
                let seed = RenderableMapSeed {
                    entity_index: source_entity_index,
                    active,
                    x: position.x,
                    y: position.y,
                };
                self.arena.map_chains.sync_entity(seed)?;
                Ok(Some(seed))
            }
            SettlementEffect::DisableSourceSlot {
                source_entity_index,
            } => {
                let Some(resident) =
                    self.dynamic_residents[usize::from(source_entity_index)].as_mut()
                else {
                    return Err(format!(
                        "source effect cannot disable non-resident slot {source_entity_index}"
                    ));
                };
                resident.active = false;
                resident.visible = false;
                self.arena.pool.disable_slot(source_entity_index);
                self.arena.slots[usize::from(source_entity_index)].control_flags |=
                    SOURCE_DISABLED_FLAG;
                let seed = RenderableMapSeed {
                    entity_index: source_entity_index,
                    active: false,
                    x: resident.position.x,
                    y: resident.position.y,
                };
                self.arena.map_chains.sync_entity(seed)?;
                Ok(Some(seed))
            }
            SettlementEffect::HouseLifecycle(_) => Ok(None),
            SettlementEffect::MissionSound {
                #[cfg(test)]
                audio_site,
                sound_id,
                source_entity_index,
                position,
                random_state,
            } => {
                self.events.push(Level1MissionEvent::MissionSound {
                    #[cfg(test)]
                    audio_site,
                    sound_id,
                    source_entity_index,
                    position,
                    random_state,
                });
                Ok(None)
            }
            SettlementEffect::CreateBuilderHouse { house } => {
                self.apply_builder_house_projection(house).map(Some)
            }
            SettlementEffect::InitializeBuilderHouse { house } => {
                self.apply_builder_house_projection(house)?;
                Ok(None)
            }
            SettlementEffect::SetBuilderHouseAction {
                source_entity_index,
                action,
            } => {
                let slot = self
                    .arena
                    .slots
                    .get_mut(usize::from(source_entity_index))
                    .ok_or_else(|| {
                        format!("Builder house action slot {source_entity_index} is out of range")
                    })?;
                if !slot.active || slot.class != HOUSE_CLASS || slot.model != HOUSE_MODEL {
                    return Err(format!(
                        "Builder house action slot {source_entity_index} is not live {HOUSE_CLASS}/{HOUSE_MODEL}"
                    ));
                }
                slot.action = action;
                self.pending_builder_house_rollbacks
                    .retain(|(slot, _)| *slot != source_entity_index);
                Ok(None)
            }
            SettlementEffect::TryEnterResident {
                resident_source_entity_index: _,
                house_source_entity_index,
            } => {
                let Some(house) =
                    self.authored_houses[usize::from(house_source_entity_index)].as_mut()
                else {
                    return Err(
                        "house entry requires the production live-world effect sink".to_owned()
                    );
                };
                if !house.source_retained() {
                    return Ok(None);
                }
                house.occupants = house.occupants.wrapping_add(1);
                Ok(None)
            }
            SettlementEffect::TryEnterVillager {
                resident_source_entity_index,
                house_source_entity_index,
            } => {
                let Some(house) =
                    self.authored_houses[usize::from(house_source_entity_index)].as_mut()
                else {
                    return Err(
                        "Villager house entry requires the production live-world effect sink"
                            .to_owned(),
                    );
                };
                if !house.active
                    || house.life < 0
                    || !house.parameter.produces_villagers()
                    || house.occupants >= i32::from(house.capacity)
                {
                    self.reject_dynamic_villager_entry(resident_source_entity_index)?;
                    return Ok(None);
                }
                house.occupants = house.occupants.wrapping_add(1);
                Ok(None)
            }
        }
    }

    pub(super) fn apply_builder_house_projection(
        &mut self,
        house: HouseState,
    ) -> Result<RenderableMapSeed, String> {
        let collision = CollisionTarget {
            entity_index: house.entity_index,
            position: house.position,
            collision_half_width: house.collision_half_width,
            collision_vertical_offset: house.collision_vertical_offset,
            collision_half_height: house.collision_half_height,
            active: house.active,
        };
        self.initial_possession_targets
            .retain(|target| target.entity_index != house.entity_index);
        if !house.parameter.possession_blocked() {
            self.initial_possession_targets.push(collision);
        }
        self.initial_source_collision_targets
            .retain(|target| target.target.entity_index != house.entity_index);
        self.initial_source_collision_targets
            .push(SourceCollisionTarget {
                target: collision,
                source_id: house.source_id,
            });
        if let Some(building) = self
            .possessed_buildings
            .iter_mut()
            .find(|building| building.entity_index == house.entity_index)
        {
            building.position = house.position;
            building.owner_entity_index = house.owner_entity_index;
            building.active = house.active;
        } else {
            self.possessed_buildings.push(Level1PossessedBuilding {
                entity_index: house.entity_index,
                position: house.position,
                owner_entity_index: house.owner_entity_index,
                player_color_index: 0,
                render_parameter_index: POSSESSED_BUILDING_RENDER_INDEX,
                base_tmap: POSSESSED_BUILDING_BASE_TMAP,
                render_mode: POSSESSED_BUILDING_RENDER_MODE,
                logical_height: POSSESSED_BUILDING_LOGICAL_HEIGHT,
                active: house.active,
            });
        }
        self.initial_building_blockers
            .retain(|blocker| blocker.source_entity_index != house.entity_index);
        self.initial_building_blockers.push(CastlePlacementBlocker {
            source_entity_index: house.entity_index,
            position: house.position,
            half_x: house.collision_half_width,
            half_y: house.collision_half_depth,
        });
        let seed = RenderableMapSeed {
            entity_index: house.entity_index,
            active: house.active,
            x: house.position.x,
            y: house.position.y,
        };
        self.arena.map_chains.sync_entity(seed)?;
        Ok(seed)
    }

    pub(crate) fn rollback_builder_house_allocation(
        &mut self,
        source_entity_index: u16,
    ) -> Result<(), String> {
        let Some(index) = self
            .pending_builder_house_rollbacks
            .iter()
            .position(|(slot, _)| *slot == source_entity_index)
        else {
            return Err(format!(
                "Builder house slot {source_entity_index} has no pending allocation rollback"
            ));
        };
        let (_, rollback) = self.pending_builder_house_rollbacks.remove(index);
        self.arena.pool.rollback_allocation(rollback.pool);
        self.arena.slots[usize::from(source_entity_index)] = rollback.source_slot;
        self.ambient_entities[usize::from(source_entity_index)] = rollback.ambient;
        Ok(())
    }

    pub(crate) fn reject_dynamic_villager_entry(
        &mut self,
        source_entity_index: u16,
    ) -> Result<(), String> {
        let Some(resident) = self.dynamic_residents[usize::from(source_entity_index)].as_mut()
        else {
            return Err(format!(
                "townie entry rejection cannot resolve resident slot {source_entity_index}"
            ));
        };
        resident.reset_counter = 0;
        resident.target_entity_index = 0;
        resident.actual_speed = resident.maximum_speed;
        resident.action = match resident.kind {
            DynamicResidentKind::Builder | DynamicResidentKind::Villager => 105,
            DynamicResidentKind::Trader => TRADER_FREE_ACTION,
            DynamicResidentKind::Archer => {
                return Err(format!(
                    "townie entry rejection received unsupported slot {source_entity_index}"
                ));
            }
        };
        if resident.kind == DynamicResidentKind::Trader {
            self.arena.slots[usize::from(source_entity_index)].action = TRADER_FREE_ACTION;
        }
        Ok(())
    }

    /// Apply effects emitted by the reset/imported Villager family. House
    /// admission is consumed atomically by `HouseFamily` before this call.
    pub fn apply_imported_villager_effects<W: FlightWorld>(
        &mut self,
        world: &W,
        villagers: &mut VillagerFamily,
        effects: &[VillagerStepEffect],
    ) {
        for effect in effects.iter().copied() {
            match effect {
                VillagerStepEffect::DeathRequested(request) => {
                    let villager = villagers
                        .villagers_mut()
                        .iter_mut()
                        .find(|row| row.entity_index == request.source_entity_index)
                        .expect("Villager death request retains its typed source");
                    self.finish_settlement_death(world, request, &mut villager.owner_entity_index);
                    villagers.disable_source_slot(request.source_entity_index);
                }
                VillagerStepEffect::TargetPlayer { .. } => {
                    self.player_archer_target_ticks = 200;
                }
                VillagerStepEffect::DeathBurst {
                    source_entity_index,
                    position,
                } => {
                    self.spawn_death_burst_from_death(source_entity_index, position);
                }
                VillagerStepEffect::DisableSourceSlot {
                    source_entity_index,
                } => {
                    self.disable_imported_source_slot(source_entity_index);
                }
                VillagerStepEffect::PopulationCensusDecrement { .. } => {
                    if self.class_5_census != 0 {
                        self.class_5_census -= 1;
                    }
                }
                VillagerStepEffect::TryEnterBuilding { .. } => {
                    unreachable!("HouseFamily consumes imported Villager entry effects")
                }
            }
        }
    }

    /// KillEntity_1C930 reads the current fixed address after each NewEvent.
    pub(super) fn finish_settlement_death<W: FlightWorld>(
        &mut self,
        world: &W,
        request: VillagerDeathRequest,
        source_owner: &mut u16,
    ) {
        let slot = request.source_entity_index;
        let original = self.arena.pool.occupant(slot);
        self.spawn_mana_sphere_from_death(
            world,
            slot,
            request.position,
            request.yaw,
            request.source_rng_after_death,
            request.mana,
            request.owner_entity_index,
        );
        if request.mana > 0 {
            *source_owner = 0;
        }
        let position = if self.arena.pool.occupant(slot) == original {
            request.position
        } else {
            self.current_source_entity_view(&FlightState::default(), slot, None)
                .expect("settlement death replacement retains its current carrier")
                .position
        };
        if self.arena.slots[usize::from(slot)].control_flags & 0x0010_0000 == 0 {
            self.spawn_death_burst_from_death(slot, position);
        }
        self.arena.pool.disable_slot(slot);
        let record = &mut self.arena.slots[usize::from(slot)];
        record.control_flags |= SOURCE_DISABLED_FLAG;
        if self.arena.pool.occupant(slot) == original {
            record.active = false;
        }
        if let Some(sphere) = self
            .mana_spheres
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            sphere.control_flags |= SOURCE_DISABLED_FLAG;
            sphere.pending_delete = true;
        }
        if let Some(burst) = self
            .death_bursts
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            burst.control_flags |= SOURCE_DISABLED_FLAG;
            burst.active = false;
        }
    }

    #[must_use]
    pub fn owns_authored_house(&self, source_entity_index: u16) -> bool {
        self.authored_houses
            .get(usize::from(source_entity_index))
            .and_then(Option::as_ref)
            .is_some()
    }

    #[deprecated(note = "use remaining_resident_behavior_mask")]
    #[must_use]
    pub const fn dynamic_resident_behavior_gap_mask(&self) -> u8 {
        self.remaining_resident_behavior_mask()
    }

    #[must_use]
    pub const fn required_resident_behavior_mask(&self) -> u8 {
        self.required_resident_behavior_mask
    }

    #[must_use]
    pub const fn observed_resident_behavior_mask(&self) -> u8 {
        self.observed_resident_behavior_mask
    }

    #[must_use]
    pub const fn remaining_resident_behavior_mask(&self) -> u8 {
        self.required_resident_behavior_mask & !self.observed_resident_behavior_mask
    }

    #[must_use]
    pub fn resident_behavior_observation_digest_v1(&self) -> u64 {
        let mut hash = Level1Fnv1a64::new();
        hash.bytes(b"mc2-level1-resident-observation-v1\0");
        hash.u8(self.required_resident_behavior_mask);
        hash.u8(self.observed_resident_behavior_mask);
        hash.u8(self.remaining_resident_behavior_mask());
        for (name, bit) in [
            (b"archer".as_slice(), RESIDENT_ARCHER_OBSERVATION),
            (b"builder".as_slice(), RESIDENT_BUILDER_OBSERVATION),
            (b"villager".as_slice(), RESIDENT_VILLAGER_OBSERVATION),
            (b"trader".as_slice(), RESIDENT_TRADER_OBSERVATION),
        ] {
            hash.bytes(name);
            hash.u8(0);
            hash.u8(bit);
            hash.u8(u8::from(self.observed_resident_behavior_mask & bit != 0));
        }
        hash.finish()
    }

    #[must_use]
    pub const fn player_archer_target_ticks(&self) -> u16 {
        self.player_archer_target_ticks
    }

    /// `ArrowAttack_216F0` cadence feedback, including allocation failure.
    pub(crate) fn mark_player_archer_targeted(&mut self) {
        self.player_archer_target_ticks = 200;
    }

    /// `sub_5EF70`: Type_str_164 word36, after a successful hostile product.
    pub(crate) fn apply_player_survived_feedback(&mut self) {
        self.player_survived_feedback = PLAYER_SURVIVED_FEEDBACK;
    }

    /// Allocate one resident requested by the exact row-major house-removal
    /// trace. The four accepted model/action pairs are the literal remc2
    /// constructors used by action 53; unknown pairs remain an error rather
    /// than being coerced to a nearby creature.
    pub fn spawn_house_resident(
        &mut self,
        position: Position,
        model: u8,
        action: u8,
        attacker_entity_index: u16,
    ) -> Result<Option<u16>, String> {
        let kind = match (model, action) {
            (4, 33) => DynamicResidentKind::Archer,
            (12, 97) => DynamicResidentKind::Builder,
            (13, 105) => DynamicResidentKind::Villager,
            (14, 113) => DynamicResidentKind::Trader,
            _ => {
                return Err(format!(
                    "unsupported house resident model/action {model}/{action}"
                ));
            }
        };
        let placeholder = SourceOccupant::Resident {
            source_entity_index: 0,
            model,
            action,
        };
        let Some(source_entity_index) = self.allocate_source_slot(placeholder) else {
            return Ok(None);
        };
        let occupant = SourceOccupant::Resident {
            source_entity_index,
            model,
            action,
        };
        self.arena
            .pool
            .replace_occupant(source_entity_index, occupant);
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            occupant,
            self.global_rng,
        );

        let phase = self.model_phase_counters[usize::from(model)];
        self.model_phase_counters[usize::from(model)] = phase.wrapping_add(1);
        let resident = settlements::resident_constructor(
            source_entity_index,
            self.arena.slots[usize::from(source_entity_index)].entity_rng,
            phase,
            position,
            kind,
            model,
            action,
            attacker_entity_index,
        );
        let entity_rng = resident.entity_rng;
        self.arena.slots[usize::from(source_entity_index)].phase = phase;
        self.arena.slots[usize::from(source_entity_index)].entity_rng = entity_rng;
        self.dynamic_residents[usize::from(source_entity_index)] = Some(resident);
        Ok(Some(source_entity_index))
    }

    /// Construct every resident requested by one house dispatch as one arena
    /// transaction. remc2 visits requests in footprint order, so the returned
    /// indices prove both request order and fallback-stack allocation order.
    /// If any constructor cannot allocate, the entire mission state remains
    /// byte-for-byte unchanged.
    pub fn spawn_house_residents_atomic(
        &mut self,
        requests: &[HouseResidentRequest],
    ) -> Result<Option<Vec<u16>>, String> {
        let mut staged = self.clone();
        let mut source_indices = Vec::with_capacity(requests.len());
        for request in requests {
            let Some(source_entity_index) = staged.spawn_house_resident(
                request.position,
                request.model,
                request.action,
                request.attacker_entity_index,
            )?
            else {
                return Ok(None);
            };
            source_indices.push(source_entity_index);
        }
        *self = staged;
        Ok(Some(source_indices))
    }

    /// Commit the mission-owned half of action 53 after the terrain footprint
    /// transaction has succeeded.
    ///
    /// Source order is resident constructors, xtype activation, then the
    /// building's map-chain unlink and disabled-slot reclamation marker.
    /// Staging the complete mission makes resident or xtype-side allocation
    /// failure incapable of leaking RNG, ownership, source slots, or events.
    pub fn commit_imported_house_demolition(
        &mut self,
        source_slot: u16,
        xtype: u8,
        requests: &[HouseResidentRequest],
    ) -> Result<Option<Vec<HouseDemolitionCommitEvent>>, String> {
        let mut staged = self.clone();
        let Some(source_indices) = staged.spawn_house_residents_atomic(requests)? else {
            return Ok(None);
        };
        let mut order = source_indices
            .iter()
            .copied()
            .zip(requests)
            .map(
                |(source_entity_index, request)| HouseDemolitionCommitEvent::ResidentCreated {
                    source_entity_index,
                    model: request.model,
                    action: request.action,
                },
            )
            .collect::<Vec<_>>();

        if xtype != 0 {
            staged.activate_group(i16::from(xtype));
            order.push(HouseDemolitionCommitEvent::XtypeActivated(xtype));
        }

        let position = staged
            .initial_source_collision_targets
            .iter()
            .find(|target| target.target.entity_index == source_slot)
            .map(|target| target.target.position)
            .or_else(|| {
                staged
                    .initial_possession_targets
                    .iter()
                    .find(|target| target.entity_index == source_slot)
                    .map(|target| target.position)
            })
            .or_else(|| {
                staged
                    .external_collision_targets
                    .iter()
                    .find(|target| target.entity_index == source_slot)
                    .map(|target| target.position)
            })
            .unwrap_or_default();
        staged.arena.map_chains.sync_entity(RenderableMapSeed {
            entity_index: source_slot,
            active: false,
            x: position.x,
            y: position.y,
        })?;
        order.push(HouseDemolitionCommitEvent::MapChainUnlinked(source_slot));
        staged.remove_imported_building(source_slot);
        order.push(HouseDemolitionCommitEvent::BuildingDisabled(source_slot));
        *self = staged;
        Ok(Some(order))
    }

    /// Source `IsNextEvent0A_2A_37740`: only overlapping class-10/model-42
    /// rows from `dword_38535` pause action 48/51 terrain dispatch.
    #[must_use]
    pub fn house_action_51_blocked(
        source_views: &[SourceEntityView],
        house_source_entity_index: u16,
    ) -> bool {
        let Some(house) = source_views
            .iter()
            .find(|view| view.source_entity_index == house_source_entity_index)
        else {
            return false;
        };
        let lists = Self::targeting_source_lists_from_views(source_views);
        lists.class_10_11_collision().any(|candidate_slot| {
            source_views.iter().any(|candidate| {
                candidate.source_entity_index == candidate_slot
                    && candidate.class == 10
                    && candidate.model == 42
                    && source_entities_overlap_xy(
                        house.position,
                        house.collision_half_width,
                        house.collision_half_depth,
                        candidate.position,
                        candidate.collision_half_width,
                        candidate.collision_half_depth,
                    )
            })
        })
    }

    /// The current-turn action-51 blocker, including `NewEvent_4A050`'s
    /// fallback side effect which clears every frozen seeker-list head.
    #[must_use]
    pub fn current_house_action_51_blocked(
        &self,
        source_views: &[SourceEntityView],
        house_source_entity_index: u16,
    ) -> bool {
        let Some(house) = source_views
            .iter()
            .find(|view| view.source_entity_index == house_source_entity_index)
        else {
            return false;
        };
        self.arena
            .targeting
            .class_10_11_collision()
            .any(|candidate_slot| {
                source_views.iter().any(|candidate| {
                    candidate.source_entity_index == candidate_slot
                        && candidate.class == 10
                        && candidate.model == 42
                        && source_entities_overlap_xy(
                            house.position,
                            house.collision_half_width,
                            house.collision_half_depth,
                            candidate.position,
                            candidate.collision_half_width,
                            candidate.collision_half_depth,
                        )
                })
            })
    }

    /// Pinned `sub_57390`: walk every geometric footprint tile row-major and
    /// then each raw head/old-link chain in place. No chain, pool, terrain,
    /// allocation, or RNG state is changed here.
    pub fn apply_house_construction_first_pass(
        &mut self,
        _frozen_source_views: &[SourceEntityView],
        house_entity_index: u16,
        house_source_id: u16,
        position: Position,
        footprint: &CastleBuildFootprint,
    ) {
        let center_x = position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = position.y.wrapping_add(128).to_be_bytes()[0];
        let start_x = center_x.wrapping_sub(footprint.width / 2);
        let start_y = center_y.wrapping_sub(footprint.height / 2);
        for row in 0..footprint.height {
            for column in 0..footprint.width {
                let x = start_x.wrapping_add(column);
                let y = start_y.wrapping_add(row);
                let tile = u16::from_le_bytes([x, y]);
                let chain = self.arena.map_chains.entity_chain(x, y);
                for source_entity_index in chain {
                    let index = usize::from(source_entity_index);
                    let Some(source) = self.arena.slots.get(index).copied() else {
                        continue;
                    };
                    if self.arena.ids[index] == house_source_id {
                        continue;
                    }
                    match source.class {
                        2 => {
                            self.arena.slots[index].control_flags |= SOURCE_DISABLED_FLAG;
                            self.house_construction_effects.push(
                                HouseConstructionSourceEffect::DrawingDisabled {
                                    house_entity_index,
                                    tile,
                                    source_entity_index,
                                },
                            );
                        }
                        5 if house_construction_kills_class_5(source.model) => {
                            self.arena.lives[index] = -1;
                            self.arena.house_links[index] = [house_source_id; 2];
                            if let Some(actor) = self
                                .actors
                                .iter_mut()
                                .find(|actor| actor.source_entity_index == source_entity_index)
                            {
                                actor.life = -1;
                            }
                            if let Some(resident) = self.dynamic_residents[index].as_mut() {
                                resident.life = -1;
                                resident.kill_credit_entity = house_source_id;
                                resident.current_attacker = house_source_id;
                            }
                            self.house_construction_effects.push(
                                HouseConstructionSourceEffect::ActorKilledAndLinked {
                                    house_entity_index,
                                    house_source_id,
                                    tile,
                                    source_entity_index,
                                },
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// Pinned `sub_377A0`/`sub_5FBD0`: traverse the frozen class-3 list and
    /// attempt one class-10/model-42 allocation for every strict XY overlap.
    /// Allocation failure leaves the parent untouched and traversal continues.
    pub fn apply_house_construction_completion(
        &mut self,
        frozen_source_views: &[SourceEntityView],
        house_entity_index: u16,
        house_position: Position,
        house_half_width: i16,
        house_half_depth: i16,
        mut footprint_dimensions: impl FnMut(u8) -> Option<(u8, u8)>,
    ) -> Result<(), String> {
        if !self.targeting_imported_lists_sampled {
            self.arena.targeting = Self::targeting_source_lists_from_views(frozen_source_views);
            self.targeting_source_views = Arc::new(frozen_source_views.to_vec());
            self.targeting_imported_lists_sampled = true;
            self.targeting_snapshot_builds_this_turn =
                self.targeting_snapshot_builds_this_turn.saturating_add(1);
        }

        // Resolve every BUILD entry before NewEvent can mutate source state.
        // A later-node replacement can only introduce selector zero; every
        // other selector belongs to a frozen row whose overlap is known now.
        let dimensions = std::array::from_fn::<_, 256, _>(|index| {
            footprint_dimensions(u8::try_from(index).expect("BUILD selector fits u8"))
        });
        let mut overlapping_parent_count = 0_usize;
        for parent_entity_index in self.arena.targeting.players() {
            let Some(parent) = frozen_source_views
                .iter()
                .find(|view| view.source_entity_index == parent_entity_index)
            else {
                continue;
            };
            if source_entities_overlap_xy(
                house_position,
                house_half_width,
                house_half_depth,
                parent.position,
                parent.collision_half_width,
                parent.collision_half_depth,
            ) {
                overlapping_parent_count = overlapping_parent_count.saturating_add(1);
                let selector =
                    self.arena.building_indices[usize::from(parent_entity_index)].to_le_bytes()[0];
                if dimensions[usize::from(selector)].is_none() {
                    return Err(format!(
                        "class-3 source slot {parent_entity_index} selects missing BUILD {selector}"
                    ));
                }
            }
        }
        let fallback_can_alias_a_parent =
            self.arena.pool.replaceable_stack.iter().any(|candidate| {
                self.arena
                    .targeting
                    .players()
                    .any(|parent| parent == *candidate)
            });
        if overlapping_parent_count > self.arena.pool.free_stack.len()
            && fallback_can_alias_a_parent
            && dimensions[0].is_none()
        {
            return Err("action-51 fallback requires BUILD 0 before source mutation".to_owned());
        }

        let mut parent_entity_index = self.arena.targeting.players_head;
        for _ in 0..ENTITY_POOL_SIZE {
            if parent_entity_index == 0 {
                break;
            }
            let live_construction = self
                .house_completion_constructions
                .iter()
                .find(|construction| {
                    construction.active && construction.source_entity_index == parent_entity_index
                })
                .copied();
            let frozen_parent = frozen_source_views
                .iter()
                .copied()
                .find(|view| view.source_entity_index == parent_entity_index);
            let Some((parent_position, parent_half_width, parent_half_depth)) = live_construction
                .map(|construction| {
                    (
                        construction.position,
                        construction.collision_half_width,
                        construction.collision_half_depth,
                    )
                })
                .or_else(|| {
                    frozen_parent.map(|parent| {
                        (
                            parent.position,
                            parent.collision_half_width,
                            parent.collision_half_depth,
                        )
                    })
                })
            else {
                parent_entity_index = self.arena.targeting.next[usize::from(parent_entity_index)];
                continue;
            };
            if !source_entities_overlap_xy(
                house_position,
                house_half_width,
                house_half_depth,
                parent_position,
                parent_half_width,
                parent_half_depth,
            ) {
                parent_entity_index = self.arena.targeting.next[usize::from(parent_entity_index)];
                continue;
            }
            let parent_index = usize::from(parent_entity_index);
            let pre_allocation_selector =
                self.arena.building_indices[parent_index].to_le_bytes()[0];
            let id = self.next_effect_id;
            let Some(allocation) =
                self.allocate_new_event_slot(SourceOccupant::CastleConstruction(id))
            else {
                self.house_construction_effects.push(
                    HouseConstructionSourceEffect::ConstructionAllocationFailed {
                        house_entity_index,
                        parent_entity_index,
                        building_index: pre_allocation_selector,
                    },
                );
                parent_entity_index = self.arena.targeting.next[parent_index];
                continue;
            };
            let source_entity_index = allocation.slot;

            // sub_50370 reads the position argument only after NewEvent. If
            // the current parent aliases the replacement, this is the zeroed
            // axis from the new record rather than a prefetched copy.
            let child_position = self.arena.axes[parent_index];
            bind_dynamic_source_record(
                &mut self.arena.slots,
                source_entity_index,
                SourceOccupant::CastleConstruction(id),
                self.global_rng,
            );
            self.arena.slots[usize::from(source_entity_index)].phase =
                source_entity_index.to_le_bytes()[0];
            self.arena.slots[usize::from(source_entity_index)].control_flags = 1;

            // sub_5FBD0 tail reads every parent field after the constructor
            // returns, preserving pointer aliasing with a replaced parent.
            let live_selector = self.arena.building_indices[parent_index].to_le_bytes()[0];
            let live_parent_id = self.arena.ids[parent_index];
            self.arena.ids[usize::from(source_entity_index)] = live_parent_id;
            let (width, height) = dimensions[usize::from(live_selector)]
                .expect("action-51 BUILD selectors were prevalidated");
            self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
            let collision_half_width = castle_shift_for_tiles(width);
            let collision_half_depth = castle_shift_for_tiles(height);
            self.house_completion_constructions
                .push(CastleConstruction {
                    id,
                    source_entity_index,
                    parent_entity_index,
                    owner_entity_index: live_parent_id,
                    position: child_position,
                    stage: live_selector,
                    collision_half_width,
                    collision_half_depth,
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
            self.arena.class_3_action_states[parent_index] = 4;
            if self.castle_exists && self.castle_source_entity_index == parent_entity_index {
                self.castle_build_state = 4;
            }
            self.house_construction_effects.push(
                HouseConstructionSourceEffect::ConstructionAllocated {
                    house_entity_index,
                    parent_entity_index,
                    source_entity_index,
                    building_index: live_selector,
                },
            );
            parent_entity_index = self.arena.targeting.next[parent_index];
        }
        Ok(())
    }

    #[must_use]
    pub fn house_construction_effects(&self) -> &[HouseConstructionSourceEffect] {
        &self.house_construction_effects
    }

    #[must_use]
    pub fn house_completion_constructions(&self) -> &[CastleConstruction] {
        &self.house_completion_constructions
    }

    #[must_use]
    pub fn raw_source_construction_selector(&self, source_entity_index: u16) -> Option<i16> {
        self.arena
            .building_indices
            .get(usize::from(source_entity_index))
            .copied()
    }

    /// Private owner-lab setup for the public C-ABI completion fixture. The
    /// parent remains an ordinary frozen class-3 row; only the two source
    /// fields consumed by `sub_5FBD0` are replaced.
    pub fn configure_action_51_completion_parent_for_qualification(
        &mut self,
        parent_entity_index: u16,
        construction_selector: u8,
        construction_axis: Position,
    ) -> bool {
        let index = usize::from(parent_entity_index);
        let Some(source) = self.arena.slots.get(index).copied() else {
            return false;
        };
        if source.class != 3 || self.arena.lives[index] < 0 {
            return false;
        }
        self.arena.building_indices[index] = i16::from(construction_selector);
        self.arena.axes[index] = construction_axis;
        true
    }

    /// Owner-lab setup for a raw-chain-only `sub_57390` row. The caller keeps
    /// the presentation chain untouched so a public turn proves gameplay does
    /// not depend on painter admission.
    pub fn configure_action_51_raw_entity_for_qualification(
        &mut self,
        source_entity_index: u16,
        class: u8,
        model: u8,
        source_id: u16,
        position: Position,
    ) -> bool {
        let index = usize::from(source_entity_index);
        if index == 0
            || index >= self.arena.slots.len()
            || !self.imported_source_slot_is_live(source_entity_index)
        {
            return false;
        }
        self.arena.slots[index] = SourceSlot {
            index: source_entity_index,
            active: true,
            class,
            model,
            action: 0,
            phase: 0,
            entity_rng: source_entity_index,
            control_flags: 8,
        };
        self.arena.ids[index] = source_id;
        self.arena.lives[index] = 100;
        self.arena.house_links[index] = [11, 12];
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_ok()
    }

    /// Owner-lab setup for the fallback branch inside one public action-51
    /// completion walk. The three rows form an ascending frozen class-3 list;
    /// only the middle row is available to `NewEvent` as a replacement.
    pub fn configure_action_51_fallback_players_for_qualification(
        &mut self,
        first: u16,
        replacement: u16,
        last: u16,
        construction_selector: u8,
        construction_axis: Position,
    ) -> bool {
        if !(first != 0
            && first < replacement
            && replacement < last
            && usize::from(last) < self.arena.slots.len())
        {
            return false;
        }
        for (index, record) in self.arena.slots.iter().enumerate() {
            if record.class == 3 && ![first, replacement, last].contains(&record.index) {
                self.arena.lives[index] = -1;
            }
        }
        for source_entity_index in [first, replacement, last] {
            let index = usize::from(source_entity_index);
            self.arena.slots[index] = SourceSlot {
                index: source_entity_index,
                active: true,
                class: 3,
                model: 1,
                action: 0,
                phase: 0,
                entity_rng: source_entity_index,
                control_flags: 8,
            };
            self.arena.pool.occupants[index] = Some(SourceOccupant::ImportedLive);
            self.arena.ids[index] = source_entity_index.wrapping_add(1_000);
            self.arena.lives[index] = 1;
            self.arena.building_indices[index] = i16::from(construction_selector);
            self.arena.axes[index] = construction_axis;
            self.arena.class_3_action_states[index] = 9;
        }
        self.arena.pool.free_stack.clear();
        self.arena.pool.replaceable.fill(false);
        self.arena.pool.replaceable[usize::from(replacement)] = true;
        self.arena.pool.replaceable_stack.clear();
        self.arena.pool.replaceable_stack.push(replacement);
        self.arena.pool.raw_replaceable_cursor = 0;
        true
    }

    /// Owner-lab setup for one public completion walk that consumes one
    /// ordinary free row, one fallback replacement outside the player list,
    /// and finally observes allocator exhaustion on the third parent.
    pub fn configure_action_51_ordinary_fallback_exhaustion_for_qualification(
        &mut self,
        parents: [u16; 3],
        ordinary: u16,
        replacement: u16,
        construction_selector: u8,
        construction_axis: Position,
    ) -> bool {
        let [first, second, third] = parents;
        let distinct = [first, second, third, ordinary, replacement];
        if !(first != 0
            && first < second
            && second < third
            && distinct
                .iter()
                .enumerate()
                .all(|(index, value)| !distinct[..index].contains(value))
            && distinct
                .iter()
                .all(|slot| usize::from(*slot) < self.arena.slots.len()))
        {
            return false;
        }
        for (index, record) in self.arena.slots.iter().enumerate() {
            if record.class == 3 && !parents.contains(&record.index) {
                self.arena.lives[index] = -1;
            }
        }
        for source_entity_index in parents {
            let index = usize::from(source_entity_index);
            self.arena.slots[index] = SourceSlot {
                index: source_entity_index,
                active: true,
                class: 3,
                model: 1,
                action: 0,
                phase: 0,
                entity_rng: source_entity_index,
                control_flags: 8,
            };
            self.arena.pool.occupants[index] = Some(SourceOccupant::ImportedLive);
            self.arena.ids[index] = source_entity_index.wrapping_add(1_000);
            self.arena.lives[index] = 1;
            self.arena.building_indices[index] = i16::from(construction_selector);
            self.arena.axes[index] = construction_axis;
            self.arena.class_3_action_states[index] = 9;
        }

        let ordinary_index = usize::from(ordinary);
        self.arena.slots[ordinary_index] = SourceSlot {
            index: ordinary,
            active: false,
            class: 0,
            model: 0,
            action: 0,
            phase: 0,
            entity_rng: 0,
            control_flags: 0,
        };
        self.arena.pool.occupants[ordinary_index] = None;
        self.arena.pool.disabled[ordinary_index] = false;
        self.arena.pool.replaceable[ordinary_index] = false;

        let replacement_index = usize::from(replacement);
        self.arena.pool.occupants[replacement_index] = Some(SourceOccupant::ImportedLive);
        self.arena.slots[replacement_index].active = true;
        self.arena.slots[replacement_index].class = 5;
        self.arena.slots[replacement_index].model = 0;
        self.arena.lives[replacement_index] = 1;
        self.arena.building_indices[replacement_index] = 87;
        self.arena.axes[replacement_index] = Position {
            x: construction_axis.x.wrapping_add(0x4000),
            y: construction_axis.y.wrapping_add(0x4000),
            z: construction_axis.z,
        };
        let replacement_axis = self.arena.axes[replacement_index];
        if self
            .arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: replacement,
                active: true,
                x: replacement_axis.x,
                y: replacement_axis.y,
            })
            .is_err()
        {
            return false;
        }

        self.arena.pool.free_stack.clear();
        self.arena.pool.free_stack.push(ordinary);
        self.arena.pool.replaceable.fill(false);
        self.arena.pool.replaceable[replacement_index] = true;
        self.arena.pool.replaceable_stack.clear();
        self.arena.pool.replaceable_stack.push(replacement);
        self.arena.pool.raw_replaceable_cursor = 0;
        true
    }

    /// Private owner-lab qualification setup for the public C ABI. It creates
    /// one real class-10/model-42 row through the same bounded allocator used
    /// by gameplay, so the following public session step exercises the actual
    /// `dword_38535` blocker rather than an internal boolean shortcut.
    pub fn inject_action_51_blocker_for_qualification(
        &mut self,
        position: Position,
        collision_half_width: i16,
        collision_half_depth: i16,
    ) -> Option<u16> {
        let id = self.next_effect_id;
        let source_entity_index =
            self.allocate_source_slot(SourceOccupant::CastleConstruction(id))?;
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            SourceOccupant::CastleConstruction(id),
            self.global_rng,
        );
        let index = usize::from(source_entity_index);
        self.arena.slots[index].control_flags = 1;
        self.arena.slots[index].phase = source_entity_index.to_le_bytes()[0];
        self.arena.ids[index] = source_entity_index;
        self.arena.lives[index] = 0;
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        self.house_completion_constructions
            .push(CastleConstruction {
                id,
                source_entity_index,
                parent_entity_index: 0,
                owner_entity_index: source_entity_index,
                position,
                stage: 0,
                collision_half_width,
                collision_half_depth,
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
        Some(source_entity_index)
    }

    #[must_use]
    pub fn raw_house_construction_state(
        &self,
        source_entity_index: u16,
    ) -> Option<(u32, i32, u16, u16, i16)> {
        let index = usize::from(source_entity_index);
        self.arena.slots.get(index).map(|slot| {
            (
                slot.control_flags,
                self.arena.lives[index],
                self.arena.house_links[index][0],
                self.arena.house_links[index][1],
                self.arena.class_3_action_states[index],
            )
        })
    }

    pub(super) fn step_dynamic_resident_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        source_slot: u16,
    ) -> Vec<SettlementEffect> {
        let Some(mut resident) = self.dynamic_residents[usize::from(source_slot)] else {
            return Vec::new();
        };
        if !resident.active {
            return Vec::new();
        }
        let original_occupant = self.arena.pool.occupant(source_slot);
        let resident_view = source_views
            .binary_search_by_key(&source_slot, |view| view.source_entity_index)
            .ok()
            .map(|index| source_views[index]);
        debug_assert!(resident_view.is_none_or(|view| {
            view.authority == SourceEntityAuthority::DynamicResident && view.model == resident.model
        }));

        let mut effects = match resident.kind {
            DynamicResidentKind::Archer => {
                // PLAN-14 owns only the Archer bit. Re-dispatch clears a stale
                // pre-implementation bit without weakening the other three
                // fail-closed resident-family markers.
                self.observed_resident_behavior_mask |= RESIDENT_ARCHER_OBSERVATION;
                self.step_dynamic_archer(world, player, source_views, &mut resident)
            }
            DynamicResidentKind::Villager => {
                // PLAN-16 closes only the Villager bit. Builder and Trader
                // retain their independent fail-closed markers.
                self.observed_resident_behavior_mask |= RESIDENT_VILLAGER_OBSERVATION;
                self.step_dynamic_villager(world, source_views, &mut resident)
            }
            DynamicResidentKind::Builder => {
                // PLAN-15 closes only the Builder bit. Trader remains the
                // sole fail-closed resident-family marker.
                self.observed_resident_behavior_mask |= RESIDENT_BUILDER_OBSERVATION;
                self.step_dynamic_builder(world, source_views, &mut resident)
            }
            DynamicResidentKind::Trader => {
                // PLAN-17 owns exactly the pinned model-14 address-table band.
                // An unrelated action must not make the fail-closed bit lie.
                if matches!(
                    resident.action,
                    TRADER_INITIAL_ACTION..=TRADER_STAGED_ACTION
                ) {
                    self.observed_resident_behavior_mask |= RESIDENT_TRADER_OBSERVATION;
                }
                self.step_dynamic_trader(world, source_views, &mut resident)
            }
        };
        if self.arena.pool.occupant(source_slot) != original_occupant {
            // A death constructor replaced the fixed address. The old
            // resident must not overwrite or hide its newborn projection.
            self.dynamic_residents[usize::from(source_slot)] = None;
            effects.retain(|effect| {
                !matches!(effect,
                SettlementEffect::DisableSourceSlot { source_entity_index }
                    if *source_entity_index == source_slot)
            });
            return effects;
        }
        resident.phase = resident.phase.wrapping_add(1);
        self.dynamic_residents[usize::from(source_slot)] = Some(resident);

        if !effects.iter().any(|effect| {
            matches!(
                effect,
                SettlementEffect::DisableSourceSlot {
                    source_entity_index
                } if *source_entity_index == source_slot
            )
        }) {
            effects.insert(
                0,
                SettlementEffect::SyncResidentProjection {
                    source_entity_index: source_slot,
                    position: resident.position,
                    active: resident.active && resident.visible,
                },
            );
        }
        effects
    }

    pub(super) fn step_dynamic_trader<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) -> Vec<SettlementEffect> {
        self.step_settlement_population(world, source_views, resident)
    }

    pub(super) fn step_dynamic_builder<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) -> Vec<SettlementEffect> {
        self.step_settlement_population(world, source_views, resident)
    }

    pub(super) fn step_settlement_population<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) -> Vec<SettlementEffect> {
        let townie_removal = resident.action == crate::villager::VILLAGER_REMOVAL_ACTION;
        let death_requested = resident.phase & 7 == 0
            && matches!(
                (resident.model, resident.action),
                (BUILDER_MODEL, BUILDER_KILL_ACTION)
                    | (TRADER_MODEL, TRADER_KILL_ACTION)
                    | (
                        BUILDER_MODEL | crate::villager::VILLAGER_MODEL,
                        crate::villager::VILLAGER_REMOVAL_ACTION
                    )
            );
        let building_source_order = self
            .arena
            .targeting
            .class_10_buildings()
            .collect::<Vec<_>>();
        let mut context = settlements::SettlementContext {
            stage: None,
            source_control_flags: &mut self.arena.slots[usize::from(resident.source_entity_index)]
                .control_flags,
            dynamic_residents: &mut self.dynamic_residents,
            class_5_census: &mut self.class_5_census,
            player_archer_target_ticks: &mut self.player_archer_target_ticks,
            global_rng: &mut self.global_rng,
            building_source_order: &building_source_order,
            house_request: None,
            death_bursts: Vec::new(),
            linked_kills: Vec::new(),
            selection_rng_draw: None,
        };
        let mut effects = match resident.kind {
            DynamicResidentKind::Builder => {
                context.step_dynamic_builder(world, source_views, resident)
            }
            DynamicResidentKind::Villager => {
                context.step_dynamic_villager(world, source_views, resident)
            }
            DynamicResidentKind::Trader => {
                context.step_dynamic_trader(world, source_views, resident)
            }
            DynamicResidentKind::Archer => unreachable!("Archer owns its own scheduled body"),
        };
        let request = context.house_request;
        let mut death_bursts = std::mem::take(&mut context.death_bursts);
        #[cfg(test)]
        let rng_draw = context.selection_rng_draw;
        drop(context);
        self.arena.slots[usize::from(resident.source_entity_index)].entity_rng =
            resident.entity_rng;
        #[cfg(test)]
        if let Some((before, after)) = rng_draw {
            self.global_rng_trace.push(GlobalRngTraceEntry {
                pass_index: self.global_rng_trace_current_pass,
                source_slot: resident.source_entity_index,
                site: GlobalRngSite::BuilderSelection,
                before,
                after,
            });
        }
        if death_requested {
            // The 109 callback has already run the Villager kernel's draw,
            // including when a post-build actor still has model 12.
            if resident.mana > 0 && !townie_removal {
                resident.entity_rng = next_rng16(resident.entity_rng);
            }
            self.finish_settlement_death(
                world,
                VillagerDeathRequest {
                    source_entity_index: resident.source_entity_index,
                    position: resident.position,
                    yaw: resident.yaw,
                    mana: resident.mana,
                    owner_entity_index: resident.owner_entity_index,
                    source_rng_after_death: resident.entity_rng,
                },
                &mut resident.owner_entity_index,
            );
            death_bursts.clear();
        }
        for (slot, position) in death_bursts {
            self.spawn_death_burst_from_death(slot, position);
        }
        if let Some(request) = request
            && let Some(construction) = self.allocate_builder_house(
                world,
                request.candidate,
                request.building_index,
                request.spec,
            )
        {
            effects.push(SettlementEffect::CreateBuilderHouse {
                house: construction.constructor,
            });
            mark_source_audio_call(SourceAudioCallTag::BuilderBuildAction96);
            effects.push(SettlementEffect::MissionSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::BuilderBuild,
                sound_id: BUILDER_BUILD_SOUND,
                source_entity_index: resident.source_entity_index,
                position: resident.position,
                random_state: self.global_rng,
            });
            effects.push(SettlementEffect::InitializeBuilderHouse {
                house: construction.initialized,
            });
            effects.push(SettlementEffect::SetBuilderHouseAction {
                source_entity_index: construction.initialized.entity_index,
                action: HOUSE_TERRAIN_TO_LIVE_ACTION,
            });
        }
        effects
    }

    pub(super) fn allocate_builder_house<W: FlightWorld>(
        &mut self,
        world: &W,
        candidate: Position,
        building_index: u8,
        spec: BuilderBuildingSpec,
    ) -> Option<BuilderHouseConstruction> {
        let pool_rollback = self.arena.pool.next_allocation_rollback()?;
        let source_entity_index = pool_rollback.slot;
        let rollback = BuilderHouseAllocationRollback {
            pool: pool_rollback,
            source_slot: self.arena.slots[usize::from(source_entity_index)],
            ambient: self.ambient_entities[usize::from(source_entity_index)],
        };
        let allocated = self.allocate_source_slot(SourceOccupant::ImportedLive)?;
        debug_assert_eq!(allocated, source_entity_index);
        self.pending_builder_house_rollbacks
            .push((source_entity_index, rollback));
        let seed = source_entity_index.wrapping_add(self.global_rng as u16);
        let phase = source_entity_index as u8;
        let position = builder_house_position(world, candidate, spec);
        let parameter = HouseParameter::level_one(building_index)
            .expect("Builder-eligible BLDGPRM row is qualified");
        let initialized = HouseState {
            entity_index: source_entity_index,
            source_id: source_entity_index,
            active: true,
            control_flags: 0x0000_000d,
            max_life: 30,
            life: 30,
            occupants: 2,
            rng: seed,
            position,
            collision_vertical_offset: 0,
            collision_half_width: (i16::from(spec.footprint_width)
                .wrapping_mul(256)
                .wrapping_add(1_280))
                >> 1,
            collision_half_depth: (i16::from(spec.footprint_height)
                .wrapping_mul(256)
                .wrapping_add(1_280))
                >> 1,
            collision_half_height: 256,
            action: 0,
            phase,
            xtype: 0,
            build_tail: 0,
            building_index,
            // BUILD dimensions are doubled by the VGA loader before this
            // source write, so `(2w * 2h) >> 4 == (w * h) >> 2`.
            capacity: i16::from(spec.footprint_width)
                .wrapping_mul(i16::from(spec.footprint_height))
                >> 2,
            owner_entity_index: 0,
            pending_damage: 0,
            pending_attacker: 0,
            pending_possession_owner: 0,
            pending_possession_payload: 0,
            parameter,
        };
        self.arena.slots[usize::from(source_entity_index)] = SourceSlot {
            index: source_entity_index,
            active: true,
            class: HOUSE_CLASS,
            model: HOUSE_MODEL,
            action: 0,
            phase,
            entity_rng: seed,
            control_flags: initialized.control_flags,
        };
        let constructor = HouseState {
            position: candidate,
            max_life: 0,
            life: 0,
            occupants: 0,
            collision_vertical_offset: 0,
            collision_half_width: 0,
            collision_half_depth: 0,
            collision_half_height: 0,
            building_index: 0,
            capacity: 0,
            ..initialized
        };
        Some(BuilderHouseConstruction {
            constructor,
            initialized,
        })
    }

    pub(super) fn step_dynamic_villager<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) -> Vec<SettlementEffect> {
        self.step_settlement_population(world, source_views, resident)
    }

    /// Consume the source kind-7 class-5 stage broadcast. Activations that
    /// occur inside the entity loop remain pending until the next turn's
    /// pre-pass.
    #[must_use]
    pub fn take_group_7_villager_release(&mut self) -> bool {
        std::mem::take(&mut self.group_7_villager_release_pending)
    }
}
