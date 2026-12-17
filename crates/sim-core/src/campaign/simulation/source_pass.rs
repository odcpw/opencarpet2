//! MC2 source-pass orchestration and pass-start membership snapshots.

#[cfg(test)]
use super::CF10_PRODUCTION_SCHEDULE_RECEIPTS;
use super::{
    CleanupPolicy, EpiloguePolicy, ResolvedSourcePlan, SourceRoute,
    creature_dispatch, projectile_threat,
};
use crate::Position;
use crate::campaign::schedule::{
    CurrentOccupant, PassPhase, ScheduleError, ScheduleReceipt, SlotResolution, SourcePass,
    SourceSchedulerWorld, VisitKind, VisitPlan, run_update_entities,
};
use crate::campaign::source_record::collision_list_member;
use crate::campaign::spec::BehaviorSelector;
use crate::native_world::{
    ENTITY_DRAW_DISABLED_BIT, GoatPlayerTarget, GoatStepEvent, ArenaCursorRow,
    ArenaObjectKind, Mc2DispatchEvent, Mc2Simulation, area_damage, creatures, economy, source_target, terrain_strip,
};
use std::collections::{BTreeMap, BTreeSet};

#[path = "visit.rs"]
mod visit;

struct CampaignSourceScheduler<'session, 'evidence> {
    owner: &'session mut Mc2Simulation,
    pass: u8,
    latched_command: crate::LatchedCommand,
    additional_commands: Option<[crate::LatchedCommand; sim_session::PARTICIPANT_SLOT_COUNT]>,
    flight_tuning: crate::FlightTuning,
    evidence: &'evidence mut Vec<crate::StepEvidence>,
    source_player_order: Vec<usize>,
    player_entity_index: u16,
    player_position: Position,
    goat_players: Vec<GoatPlayerTarget>,
    pass_start_mana_sphere_slots: BTreeSet<u16>,
    /// Fixed UpdateEntities class-5 model buckets. Membership is rebuilt once
    /// before the numeric scan; callbacks read member fields live.
    pass_start_class5_model_slots: [Vec<u16>; 29],
    pass_start_class3_slots: Vec<u16>,
    /// Frozen source class-9 membership, in the pool order used to build
    /// dword_38531. Callback reads resolve each member's current carrier.
    pass_start_class9_slots: Vec<u16>,
    pass_start_capture_slots: Vec<u16>,
    effect_lists: area_damage::EffectLists,
    pass_start_settlement_building_slots: Vec<u16>,
    /// The same pass-start census across imported and typed class-5 carriers.
    /// Post-pass objectives consume this frozen presence rather than rescanning
    /// rows after callbacks may have hidden or created them.
    pass_start_class5_model_present: [bool; 29],
    /// Frozen source list used by the post-pass type-9 objective service.
    pass_start_model45_building_selectors: Vec<u8>,
    pass_start_castle_auxiliary_membership: economy::castle_children::CastleAuxiliaryMembership,
    pass_start_castle_root_slots: BTreeSet<u16>,
    goat_begin_events: BTreeMap<u16, Vec<GoatStepEvent>>,
}

impl<'session, 'evidence> CampaignSourceScheduler<'session, 'evidence> {
    fn new(
        owner: &'session mut Mc2Simulation,
        pass: u8,
        latched_command: crate::LatchedCommand,
        flight_tuning: crate::FlightTuning,
        evidence: &'evidence mut Vec<crate::StepEvidence>,
    ) -> Self {
        let player_entity_index = owner.session.state.live.core.state.entity_index;
        let player_position = owner.session.state.live.core.state.position;
        Self {
            owner,
            pass,
            latched_command,
            additional_commands: None,
            flight_tuning,
            evidence,
            source_player_order: Vec::new(),
            player_entity_index,
            player_position,
            goat_players: Vec::new(),
            pass_start_mana_sphere_slots: BTreeSet::new(),
            pass_start_class5_model_slots: std::array::from_fn(|_| Vec::new()),
            pass_start_class3_slots: Vec::new(),
            pass_start_class9_slots: Vec::new(),
            pass_start_capture_slots: Vec::new(),
            effect_lists: Default::default(),
            pass_start_settlement_building_slots: Vec::new(),
            pass_start_class5_model_present: [false; 29],
            pass_start_model45_building_selectors: Vec::new(),
            pass_start_castle_auxiliary_membership: Default::default(),
            pass_start_castle_root_slots: BTreeSet::new(),
            goat_begin_events: BTreeMap::new(),
        }
    }
}

impl SourceSchedulerWorld for CampaignSourceScheduler<'_, '_> {
    type Selector = ResolvedSourcePlan;
    type Epilogue = EpiloguePolicy;
    type Cleanup = CleanupPolicy;
    type Progress = ();
    type Error = String;

    fn phase(
        &mut self,
        pass: SourcePass,
        phase: PassPhase,
    ) -> std::result::Result<(), Self::Error> {
        debug_assert_eq!(pass, SourcePass::UpdateEntities);
        self.owner
            .session
            .state
            .live
            .terrain
            .sync_source_voxels()
            .map_err(|error| error.to_string())?;
        match phase {
            PassPhase::RngPrepass => {
                self.owner.flush_shared_effects();
                self.source_player_order = self.owner.refresh_spell_owner_candidates();
                self.player_entity_index = self.owner.session.state.live.core.state.entity_index;
                self.player_position = self.owner.session.state.live.core.state.position;
                // Retain event chronology across all source slots in this pass;
                // individual handlers must not erase an earlier pickup row.
                self.owner
                    .session
                    .state
                    .live
                    .shared_spells
                    .pickup_events
                    .clear();
                self.goat_players = self.owner.goat_player_targets();
                self.owner.session.state.live.arena.advance_global_rng();
            }
            PassPhase::FollowingPassCleanup => {
                self.owner.capture_voxel_deaths()?;
                {
                    let live = &mut self.owner.session.state.live;
                    live.ordinary
                        .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)?;
                }
                let dynamic_slots = self
                    .owner
                    .session
                    .state
                    .live
                    .arena
                    .live_arena_slots()
                    .into_iter()
                    .map(|(slot, _)| slot)
                    .collect::<BTreeSet<_>>();
                let hidden_imported = self
                    .owner
                    .session
                    .state
                    .live
                    .arena
                    .entities
                    .iter()
                    .filter(|entity| {
                        entity.active
                            && entity.drawing_disabled()
                            && !dynamic_slots.contains(&entity.index)
                    })
                    .map(|entity| (entity.index, entity.entity_rng))
                    .collect::<Vec<_>>();
                for (source_slot, source_rng) in hidden_imported {
                    let live = &mut self.owner.session.state.live;
                    let position = live.arena.entities[usize::from(source_slot)].position;
                    let links = (
                        live.arena.objects.map_chains.old_map_entity(source_slot),
                        live.arena.objects.map_chains.next_entity(source_slot),
                    );
                    crate::world::effects::sync_position(
                        &mut live.arena,
                        &mut live.terrain,
                        source_slot,
                        position,
                        false,
                        false,
                    )?;
                    live.arena.entities[usize::from(source_slot)].set_map_links(links.0, links.1);
                    live.arena.entities[usize::from(source_slot)].reclaim_source_row();
                    live.arena.effects.forget_source_slot(source_slot);
                    live.arena.clear_raw_creature_origin(source_slot);
                    let reclaimed = live.arena.entities[usize::from(source_slot)].clone();
                    live.shared_spells.sync_pickup_from_authority(&reclaimed);
                    if let Some(root) = live
                        .imported_switch_roots
                        .iter_mut()
                        .find(|root| root.source_slot == source_slot)
                    {
                        // This compatibility mirror is derived from the raw
                        // imported row; it never owns callback scheduling.
                        root.active = false;
                        root.drawing_enabled = false;
                    }
                    live.arena
                        .objects
                        .release_slot(source_slot, Some(source_rng));
                }
                {
                    let live = &mut self.owner.session.state.live;
                    for (slot, position) in
                        crate::native_world::effects::hidden_slots(&live.arena)
                    {
                        let links = (
                            live.arena.objects.map_chains.old_map_entity(slot),
                            live.arena.objects.map_chains.next_entity(slot),
                        );
                        crate::world::effects::sync_position(
                            &mut live.arena,
                            &mut live.terrain,
                            slot,
                            position,
                            false,
                            false,
                        )?;
                        live.arena.entities[usize::from(slot)].set_map_links(links.0, links.1);
                    }
                }
                let live = &mut self.owner.session.state.live;
                let economy = &mut live.arena;
                crate::native_world::prepare_fire_spheres_reclaim(economy)?;
                crate::native_world::prepare_spell_flyers_reclaim(economy, &mut live.terrain)?;
                let castle_slots = economy
                    .live_arena_slots()
                    .into_iter()
                    .filter(|(_, kind)| {
                        matches!(
                            kind,
                            ArenaObjectKind::CastleChild
                                | ArenaObjectKind::CastleController
                                | ArenaObjectKind::CastleDefender
                                | ArenaObjectKind::CastleAuxiliary
                        )
                    })
                    .map(|(slot, _)| slot)
                    .collect::<Vec<_>>();
                for slot in castle_slots {
                    let context = source_target::Context {
                        collision_shapes: self.owner.session.definition.collision_shapes(),
                        map_type: Some(live.terrain.map_type()),
                        ..Default::default()
                    };
                    if let Some(view) = source_target::read(economy, context, slot)?
                        && view.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
                    {
                        economy.retain_castle_target(view);
                    }
                }
                economy.reclaim_deferred_bee_creatures_at_source_boundary();
                economy.reclaim_possession_rows_at_source_boundary();
                crate::world::effects::lighting::prepare_fireball_reclaim(
                    economy,
                    &mut live.terrain,
                )?;
                economy.reclaim_fireball_rows_at_source_boundary();
                economy.reclaim_death_burst_rows_at_source_boundary();
                economy.reclaim_hidden_authored_model45_rows_at_source_boundary();
                // `UpdateEntities_57730` runs sub_57F20 for hidden rows before
                // rebuilding lists or dispatching any callback.
                economy.reclaim_hidden_castle_rows_at_source_boundary();
                economy.reclaim_hidden_archer_rows_at_source_boundary();
                crate::native_world::creatures::settlements::trader::prepare_reclaim(economy, &mut live.terrain)?;
                economy.reclaim_hidden_trader_rows_at_source_boundary();
                economy.reclaim_hidden_goat_rows_at_source_boundary();
                economy.reclaim_hidden_worm_rows_at_source_boundary();
                crate::native_world::creatures::firefly::retire_hidden_summoned_stage_at_source_boundary(
                    economy,
                    &mut live.terrain,
                )?;
                crate::native_world::creatures::dragon::prepare_retiring_dragon_rows(economy, &mut live.terrain)?;
                crate::native_world::creatures::dragon::retire_hidden_boss_dragons_at_source_boundary(economy);
                crate::world::fields::retire_hidden_wind_projections(economy, &mut live.terrain)?;
                area_damage::retire_hidden_player_death_markers(economy, &mut live.terrain)?;
                terrain_strip::prepare_trigger_reclaim(economy, &mut live.terrain)?;
                crate::world::scenery::trees::prepare_reclaim(economy, &mut live.terrain)?;
                crate::native_world::effects::prepare_retained_effects_reclaim(economy)?;
                economy.reclaim_inactive_slots_at_source_boundary();
                economy.prune_dynamic_dragon_part_origins();
                economy.prune_hosted_creature_origins();
                economy.prune_hosted_world_origins();
            }
            PassPhase::RebuildMemberships => {
                {
                    let live = &mut self.owner.session.state.live;
                    // Reset packages retain already-constructed Dragon roots
                    // and bodies. Transfer their current state to the same
                    // carriers used by later authored births before list
                    // capture; never reconstruct them through NewEvent.
                    creatures::dragon::adopt_imported_before_source_lists(
                        &mut live.arena,
                        &self.owner.session.definition.presentation.particles,
                    )?;
                    creatures::skeleton::mc2::promote_authored_before_source_lists(
                        &mut live.arena,
                        &self.owner.session.definition.presentation.particles,
                        &self.owner.session.definition.presentation.entity_parameters,
                    )?;
                    self.effect_lists = area_damage::capture_effect_lists(
                        &mut live.arena,
                        Some(area_damage::ActorDomains::new(
                            &mut live.goats,
                            &mut live.ordinary,
                        )),
                    );
                    self.effect_lists.retain_class5_chains(&mut live.arena);
                }
                let human_bodies = self.owner.lockstep_tick.map(|_| {
                    self.owner.human_targets().map(|(_, entity, _)| entity).collect::<Vec<_>>()
                });
                {
                    let economy = &mut self.owner.session.state.live.arena;
                    economy.rebuild_possession_guidance_source_slots();

                    self.pass_start_class5_model_slots = economy.rebuilt_class5_model_slots();
                    let mut class9 = BTreeSet::new();
                    class9.extend(economy.entities.iter().filter_map(|row| {
                        (row.active && row.class == 9 && (1..1000).contains(&row.index))
                            .then_some(row.index)
                    }));
                    class9.extend(economy.castle_projectiles().iter().filter_map(|row| {
                        (row.active
                            && row.source_class == 9
                            && (1..1000).contains(&row.source_entity_index))
                        .then_some(row.source_entity_index)
                    }));
                    class9.extend(economy.fireball_projectiles().iter().filter_map(|row| {
                        (row.active
                            && row.source_class == 9
                            && (1..1000).contains(&row.source_entity_index))
                        .then_some(row.source_entity_index)
                    }));
                    class9.extend(economy.possession_projectiles().iter().filter_map(|row| {
                        (row.active
                            && row.source_class == 9
                            && (1..1000).contains(&row.source_entity_index))
                        .then_some(row.source_entity_index)
                    }));
                    self.pass_start_class9_slots = class9.into_iter().collect();
                    // Reuse the frozen intrusive class list, which also
                    // includes the typed Castle at its source-list position.
                    self.pass_start_class3_slots = self
                        .effect_lists
                        .class3_slots(economy)
                        .iter()
                        .copied()
                        .filter(|slot| {
                            if let Some(castle) = economy.castle_at(*slot) {
                                castle.source_class == 3
                                    && castle.life >= 0
                                    && economy.map_chains.is_linked(*slot)
                            } else {
                                economy.entities.get(usize::from(*slot)).is_some_and(|row| {
                                    row.active && row.class == 3 && row.life >= 0
                                })
                            }
                        })
                        .collect();
                    if let Some(human_bodies) = human_bodies {
                        for entity in human_bodies {
                            if !self.pass_start_class3_slots.contains(&entity) {
                                self.pass_start_class3_slots.push(entity);
                            }
                        }
                    }
                    // Source dword_38535, frozen with the other class heads.
                    // Its capture controller has no life>=0 admission gate.
                    self.pass_start_capture_slots = economy
                        .entities
                        .iter()
                        .filter(|row| row.active && collision_list_member(row.class, row.model))
                        .map(|row| row.index)
                        .collect();
                    self.pass_start_class5_model_present = std::array::from_fn(|model| {
                        !self.pass_start_class5_model_slots[model].is_empty()
                    });
                }
                let live = &self.owner.session.state.live;
                let selectors = live
                    .ordinary
                    .current_building_rows(&live.arena)
                    .into_iter()
                    .map(|(_, selector, _)| selector)
                    .collect::<Vec<_>>();
                self.owner
                    .session
                    .state
                    .live
                    .source_model45_building_selectors
                    .clone_from(&selectors);
                self.pass_start_model45_building_selectors = selectors;
                let live = &self.owner.session.state.live;
                self.pass_start_settlement_building_slots =
                    live.ordinary.settlement_building_slots(&live.arena);
            }
            PassPhase::PreDispatch => {
                let live = &mut self.owner.session.state.live;
                live.sync_castle_player_relations();
                let targets = source_target::Context {
                    spells: Some(&live.shared_spells),
                    map_type: Some(live.terrain.map_type()),
                    player: Some((
                        live.core.state.entity_index,
                        live.core.state.position,
                        live.player_life,
                    )),
                    player_orientation: Some((
                        live.core.state.yaw,
                        live.core.state.roll_accumulator,
                    )),
                    collision_shapes: self.owner.session.definition.collision_shapes(),
                    ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                };
                creatures::stage_route::update_shared_stage_variables(
                    &mut live.core.runtime,
                    &live.arena,
                    targets,
                    &self.pass_start_class5_model_slots,
                )?;
                // Authored groups are consumed synchronously by the numeric
                // source callback which fires their class-11 producer.  A
                // live producer row is not itself proof that the callback has
                // fired: eager family scans here used to construct later
                // groups before slot 1, outside remc2's UpdateEntities walk.
                self.owner.sync_model76_targets_from_entities();
                self.pass_start_mana_sphere_slots = self
                    .owner
                    .session
                    .state
                    .live
                    .arena
                    .live_arena_cursor_rows()
                    .into_iter()
                    .filter(|row| row.kind == ArenaObjectKind::ManaSphere)
                    .map(|row| row.source_slot)
                    .collect();
                self.pass_start_castle_auxiliary_membership = self
                    .owner
                    .session
                    .state
                    .live
                    .arena
                    .objects
                    .castle_auxiliary_membership(&self.owner.session.state.live.arena.entities);
                self.pass_start_castle_root_slots = self
                    .owner
                    .session
                    .state
                    .live
                    .arena
                    .live_castles()
                    .map(|castle| castle.source_entity_index)
                    .collect();
                self.goat_begin_events.clear();
                {
                    let live = &mut self.owner.session.state.live;
                    let definition = &self.owner.session.definition;
                    creatures::bee::mc2::adopt_imported_bees_with_policy(
                        &mut live.arena,
                        |handle| definition.initial_bee_policy(handle),
                    );
                    live.goats.prepare_runtime_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots,
                    )?;
                    let state = live.core.state;
                    creatures::bee::mc2::stage_prepass_in_arena(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots,
                        &self.pass_start_class3_slots,
                        Some((
                            state.entity_index,
                            state.position,
                            state.yaw,
                            state.roll_accumulator,
                        )),
                    );
                    let targets = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((state.entity_index, state.position, live.player_life)),
                        player_orientation: Some((state.yaw, state.roll_accumulator)),
                        collision_shapes: self.owner.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    creatures::stage_route::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[3],
                    )?;
                    creatures::worm::dynamic::prepare_alliance_stage_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots[3],
                        targets,
                    )?;
                    crate::native_world::creatures::archer::mc2::prepare_archer_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots,
                    );
                    creatures::stage_route::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[9],
                    )?;
                    creatures::settlements::runtime::prepare_source_pass(
                        &mut live.arena,
                        &mut live.ordinary,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots,
                    );
                    crate::native_world::creatures::creature_15::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &live.terrain,
                        &self.pass_start_class5_model_slots,
                    );
                    // Settlement preparation mutates ordinary carriers.
                    // Firefly reads their current values at this source
                    // point, after that prepass and without retaining its
                    // earlier immutable borrow across the mutation.
                    let state = live.core.state;
                    let targets = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((state.entity_index, state.position, live.player_life)),
                        player_orientation: Some((state.yaw, state.roll_accumulator)),
                        collision_shapes: self.owner.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    crate::native_world::creatures::firefly::prepare_stage_pass_in_arena(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots
                            [usize::from(crate::native_world::creatures::firefly::FIREFLY_MODEL)],
                        targets,
                    )?;
                    crate::native_world::creatures::dragon::prepare_boss_stage_pass(
                        &mut live.arena,
                        &self.pass_start_class5_model_slots[0],
                    );
                    crate::native_world::creatures::dragon::prepare_alliance_stage_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots[0],
                        targets,
                    )?;
                    creatures::spider::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &live.terrain,
                        &self.pass_start_class5_model_slots,
                        &self.owner.session.definition.presentation.particles,
                    )?;
                    {
                        let mut context = creatures::creature_22::mc2::Context {
                            arena: &mut live.arena,
                            runtime: &mut live.core.runtime,
                            terrain: &mut live.terrain,
                            particles: &self.owner.session.definition.presentation.particles,
                            players: &live.core.players,
                            families: &self.pass_start_class5_model_slots,
                            class3: &self.pass_start_class3_slots,
                            outcome: Default::default(),
                            error: None,
                        };
                        creatures::creature_22::mc2::prepare_source_pass(&mut context);
                        context.finish()?;
                    }
                    creatures::creature_24::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &live.terrain,
                        &self.pass_start_class5_model_slots,
                        &self.owner.session.definition.presentation.particles,
                    )?;
                    creatures::creature_16::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots[16],
                    );
                    let targets = source_target::Context {
                        spells: Some(&live.shared_spells),
                        map_type: Some(live.terrain.map_type()),
                        player: Some((state.entity_index, state.position, live.player_life)),
                        player_orientation: Some((state.yaw, state.roll_accumulator)),
                        collision_shapes: self.owner.session.definition.collision_shapes(),
                        ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                    };
                    creatures::creature_17::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[17],
                    )?;
                    creatures::creature_23::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots[23],
                    );
                    creatures::creature_18::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[18],
                    )?;
                    creatures::creature_21::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[21],
                    )?;
                    creatures::stage_route::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[27],
                    )?;
                    creatures::creature_26::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[26],
                    )?;
                    creatures::creature_28::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        targets,
                        &self.pass_start_class5_model_slots[28],
                    )?;
                    creatures::creature_25::mc2::prepare_source_pass(
                        &mut live.arena,
                        &mut live.core.runtime,
                        &self.pass_start_class5_model_slots[25],
                        targets,
                    )?;
                    let human_positions: Vec<crate::Position> =
                        if live.lockstep_tick.is_some() {
                            let mut positions = vec![state.position];
                            for flight in live.core.participant_flights.iter().flatten() {
                                let entity = flight.state.entity_index;
                                if live
                                    .arena
                                    .entities
                                    .get(usize::from(entity))
                                    .is_some_and(|row| {
                                        row.active
                                            && row.class == 3
                                            && row.model == 0
                                            && row.life >= 0
                                            && !row.drawing_disabled()
                                    })
                                {
                                    positions.push(flight.state.position);
                                }
                            }
                            positions
                        } else {
                            vec![state.position]
                        };
                    creature_dispatch::prepare_proximity(
                        &mut live.arena,
                        &mut live.ordinary,
                        &self.pass_start_class5_model_slots,
                        &human_positions,
                    );
                }
                let live = &mut self.owner.session.state.live;
                projectile_threat::account(
                    &mut live.arena,
                    &mut live.core.players,
                    &mut live.rival_wizards,
                    &mut live.shared_spells,
                );
                self.owner.step_cave_ground_feature_prepass()?;
                self.owner
                    .session
                    .state
                    .live
                    .terrain
                    .sync_source_voxels()
                    .map_err(|error| error.to_string())?;
                let begin_events = self
                    .owner
                    .session
                    .state
                    .live
                    .goats
                    .begin_source_turn(&self.goat_players);
                for event in begin_events {
                    if let GoatStepEvent::Reclaimed { entity_index } = event {
                        // The reclaimed row is no longer eligible for the
                        // numeric callback scan, so publish its prologue
                        // receipt at the real reclaim seam rather than
                        // waiting for a callback that cannot occur.
                        self.owner.push_dispatch_effect(Mc2DispatchEvent::Goat {
                            pass: self.pass,
                            source_slot: entity_index,
                            events: vec![event].into_boxed_slice(),
                        });
                    } else {
                        self.goat_begin_events.entry(0).or_default().push(event);
                    }
                }
                // Source159E0 observes the prior capacity.60F00 follows all
                // stage/threat/cave preparation and precedes the numeric walk.
                let live = &mut self.owner.session.state.live;
                live.arena
                    .objects
                    .rebuild_owner_mana_projection_at_source_boundary(&live.arena.entities);
                live.arena
                    .rebuild_settlement_mana_rows(live.ordinary.houses());
                live.arena.rebuild_source_owner_max_mana_projection();
                live.publish_source_mana_capacities();
            }
            PassPhase::PostDispatch => {
                self.owner.session.state.live.goats.finish_source_turn();
                self.owner.flush_shared_effects();
                // Source585D0 observes final terrain before21F60's
                // registered protection. The family writes only source Z;
                // publish those same poses to the existing player carriers.
                self.owner
                    .session
                    .state
                    .live
                    .terrain
                    .sync_source_voxels()
                    .map_err(|error| error.to_string())?;
                let clearance = self
                    .owner
                    .session
                    .definition
                    .presentation
                    .entity_parameters
                    .get(66)
                    .map(|row| i16::from_le_bytes([row[12], row[13]]))
                    .ok_or("source player clearance parameter66 is absent")?;
                let slots = self
                    .effect_lists
                    .current_class3_slots(&self.owner.session.state.live.arena);
                let live = &mut self.owner.session.state.live;
                let changed =
                    crate::world::terrain::disasters::mc2::runtime::clamp_player_clearance(
                        &mut live.arena,
                        &live.terrain,
                        &slots,
                        clearance,
                    );
                for (slot, position) in changed {
                    if slot == self.player_entity_index {
                        live.core.state.position = position;
                        self.player_position = position;
                    }
                    live.shared_spells.sync_player_entity_from_authority(
                        &live.arena.entities[usize::from(slot)],
                    );
                }
                let live = &mut self.owner.session.state.live;
                let slot = live
                    .core
                    .runtime
                    .registered_protection_slot()
                    .ok_or("source registered-protection word is absent")?;
                if slot != 0 {
                    let class9 = if self.effect_lists.is_current(&live.arena) {
                        &self.pass_start_class9_slots[..]
                    } else {
                        &[]
                    };
                    creatures::creature_10::protection::apply(
                        &mut live.arena,
                        &mut live.terrain,
                        slot,
                        &mut live.shared_spells,
                        &self.owner.session.definition.presentation.particles,
                        class9,
                    )?;
                }
                self.owner.capture_voxel_deaths()?;
            }
        }
        Ok(())
    }

    fn resolve(
        &self,
        _pass: SourcePass,
        _scan: u16,
        slot: u16,
    ) -> SlotResolution<Self::Selector, Self::Epilogue, Self::Cleanup> {
        let Some(plan) = self
            .owner
            .resolve_source_plan(slot, self.player_entity_index)
        else {
            return SlotResolution::Inactive;
        };
        let semantic_error = match &plan {
            ResolvedSourcePlan::Callback(visit) => {
                self.owner.validate_semantic_source_visit(slot, visit).err()
            }
            _ => None,
        };
        match plan {
            ResolvedSourcePlan::Callback(ref visit)
                if semantic_error.is_none()
                    && super::source_routing::accepts_handler(visit.route, visit.handler) =>
            {
                let Some(before) = visit.phase else {
                    let message = format!(
                        "UpdateEntities selector {:?} at source slot {slot} has no authoritative byte-0x3E carrier",
                        visit.key.selector
                    );
                    return SlotResolution::Unknown {
                        selector: ResolvedSourcePlan::Unknown {
                            key: visit.key.clone(),
                            route: visit.route,
                            phase: None,
                            message,
                        },
                    };
                };
                let generation = self.owner.session.state.live.arena.slot_generation(slot);
                let epilogue = match visit.route {
                    SourceRoute::Nyphur
                    | SourceRoute::Dolmen
                    | SourceRoute::ExitSwitch
                    | SourceRoute::PossessionHolder
                    | SourceRoute::CastleHolder
                    | SourceRoute::FireballHolder => EpiloguePolicy::SchedulerAdvance {
                        before,
                        route: visit.route,
                        generation,
                    },
                    SourceRoute::Player
                        if visit.key.selector
                            == (BehaviorSelector::ClassAction {
                                class: 3,
                                action: 0,
                            }) =>
                    {
                        EpiloguePolicy::SchedulerAdvance {
                            before,
                            route: visit.route,
                            generation,
                        }
                    }
                    SourceRoute::Dynamic(row)
                        if matches!(
                            row.kind,
                            ArenaObjectKind::AuthoredDragonPart
                                | ArenaObjectKind::AuthoredClass5Model3Child
                                | ArenaObjectKind::AuthoredModel32
                                | ArenaObjectKind::AuthoredModel45
                                | ArenaObjectKind::CastleDefender
                                | ArenaObjectKind::CastleProjectile
                                | ArenaObjectKind::FireballProjectile
                                | ArenaObjectKind::ManaCarrier
                                | ArenaObjectKind::Model17SpawnedChild
                                | ArenaObjectKind::Model6SpawnedChild
                                | ArenaObjectKind::BeyondSightPulseEffect
                                | ArenaObjectKind::ManaAttraction
                                | ArenaObjectKind::AuthoredSwitchProducer
                                | ArenaObjectKind::TerrainStripCloseTrigger
                        ) =>
                    {
                        EpiloguePolicy::SchedulerAdvance {
                            before,
                            route: visit.route,
                            generation,
                        }
                    }
                    SourceRoute::Imported => EpiloguePolicy::SchedulerAdvance {
                        before,
                        route: visit.route,
                        generation,
                    },
                    _ => EpiloguePolicy::EnsureDelegateAdvanced {
                        before,
                        route: visit.route,
                        generation: match visit.route {
                            SourceRoute::Dynamic(row) => Some(row.generation),
                            _ => None,
                        },
                    },
                };
                SlotResolution::Eligible(VisitPlan {
                    selector: plan,
                    kind: VisitKind::Callback,
                    epilogue: Some(epilogue),
                    cleanup: None,
                })
            }
            ResolvedSourcePlan::Callback(visit) => {
                let message = semantic_error.unwrap_or_else(|| {
                    format!(
                        "registry handler {:?} cannot consume {:?} for {:?}",
                        visit.handler, visit.route, visit.key.selector
                    )
                });
                SlotResolution::Unknown {
                    selector: ResolvedSourcePlan::Unknown {
                        key: visit.key,
                        route: visit.route,
                        phase: visit.phase,
                        message,
                    },
                }
            }
            ResolvedSourcePlan::NoCallback { .. } => SlotResolution::Eligible(VisitPlan {
                selector: plan,
                kind: VisitKind::NoCallback,
                epilogue: None,
                cleanup: None,
            }),
            ResolvedSourcePlan::InvalidSelectorHide { .. } => {
                SlotResolution::Eligible(VisitPlan {
                    selector: plan,
                    kind: VisitKind::Terminal,
                    epilogue: None,
                    cleanup: Some(CleanupPolicy::HideInvalidSelector),
                })
            }
            ResolvedSourcePlan::Unknown { .. } => SlotResolution::Unknown { selector: plan },
        }
    }

    fn callback(
        &mut self,
        _pass: SourcePass,
        _scan: u16,
        slot: u16,
        selector: &Self::Selector,
    ) -> std::result::Result<(), Self::Error> {
        let ResolvedSourcePlan::Callback(visit) = selector else {
            return Err("scheduler attempted callback for a non-callback selector".to_owned());
        };
        let heal_caster = self.owner.coop_heal_caster(slot);
        if let Some(human) = self.owner.human_spell_owner(slot)
            && human != usize::from(self.owner.runtime.local_player_slot)
        {
            let primary = self.owner.enter_human(human);
            let old_entity = std::mem::replace(&mut self.player_entity_index, self.owner.state.entity_index);
            let old_position = std::mem::replace(&mut self.player_position, self.owner.state.position);
            let result = self.dispatch_source_visit(slot, visit);
            self.player_entity_index = old_entity;
            self.player_position = old_position;
            self.owner.leave_human(primary);
            result?;
        } else {
            self.dispatch_source_visit(slot, visit)?;
        }
        if let Some(caster) = heal_caster {
            self.owner.coop_heal_downed_ally(caster).map_err(|error| error.to_string())?;
        }
        self.owner
            .session
            .state
            .live
            .terrain
            .sync_source_voxels()
            .map_err(|error| error.to_string())?;
        self.owner.capture_voxel_deaths()?;
        Ok(())
    }

    fn epilogue(
        &mut self,
        _pass: SourcePass,
        _scan: u16,
        slot: u16,
        instruction: &Self::Epilogue,
        current: &CurrentOccupant<Self::Selector>,
    ) -> std::result::Result<(), Self::Error> {
        match *instruction {
            EpiloguePolicy::SchedulerAdvance {
                before,
                route,
                generation,
            } => {
                let current_route = match current {
                    CurrentOccupant::Known { selector, .. } => selector.route(),
                    CurrentOccupant::Inactive => route,
                };
                let replaced =
                    self.owner.session.state.live.arena.slot_generation(slot) != generation;
                let current_before = if replaced {
                    // NewEvent can replace the callback's own fixed address.
                    // Its constructor's phase, not the dead actor's phase,
                    // receives the source common increment.
                    match current {
                        CurrentOccupant::Known { selector, .. } => selector.phase(),
                        CurrentOccupant::Inactive => None,
                    }
                    .or_else(|| self.owner.retained_source_phase(slot, current_route))
                    .ok_or_else(|| format!("replacement source slot {slot} has no phase carrier"))?
                } else {
                    before
                };
                self.owner
                    .advance_outer_owned_phase(slot, current_route)?;
                let after = self
                    .owner
                    .resolve_source_plan(slot, self.player_entity_index)
                    .and_then(|plan| plan.phase())
                    .or_else(|| self.owner.retained_source_phase(slot, current_route))
                    .ok_or_else(|| format!("source slot {slot} lost its phase after epilogue"))?;
                if after != current_before.wrapping_add(1) {
                    return Err(format!(
                        "scheduler epilogue at source slot {slot} advanced phase {current_before} -> {after}, expected {}; original={route:?} current={current:?}",
                        current_before.wrapping_add(1),
                    ));
                }
            }
            EpiloguePolicy::EnsureDelegateAdvanced {
                before,
                route,
                generation,
            } => {
                let current_generation = generation.map(|_| {
                    self.owner
                        .session
                        .state
                        .live
                        .arena
                        .objects
                        .slot_generation(slot)
                });
                let replaced = generation
                    .zip(current_generation)
                    .is_some_and(|(original, current)| current != original);
                let current_route = match current {
                    CurrentOccupant::Known { selector, .. } => selector.route(),
                    CurrentOccupant::Inactive if replaced => {
                        let economy = &self.owner.session.state.live.arena.objects;
                        if economy
                            .death_bursts()
                            .iter()
                            .any(|row| row.source_entity_index == slot)
                        {
                            SourceRoute::Dynamic(ArenaCursorRow {
                                source_slot: slot,
                                generation: current_generation.unwrap_or_default(),
                                kind: ArenaObjectKind::DeathBurst,
                            })
                        } else {
                            route
                        }
                    }
                    CurrentOccupant::Inactive => route,
                };
                let mut after = match current {
                    CurrentOccupant::Known { selector, .. } => selector.phase(),
                    CurrentOccupant::Inactive => None,
                }
                .or_else(|| {
                    self.owner
                        .retained_source_phase(slot, current_route)
                })
                .ok_or_else(|| {
                    format!(
                        "delegate-owned epilogue at source slot {slot} has no observable current phase: original={route:?} current={current:?} generation={generation:?}->{current_generation:?}"
                    )
                })?;
                let current_before = if replaced { slot as u8 } else { before };
                if after == current_before {
                    self.owner
                        .advance_outer_owned_phase(slot, current_route)?;
                    after = self
                        .owner
                        .retained_source_phase(slot, current_route)
                        .or_else(|| {
                            self.owner
                                .resolve_source_plan(slot, self.player_entity_index)
                                .and_then(|plan| plan.phase())
                        })
                        .ok_or_else(|| {
                            format!(
                                "source slot {slot} lost its current phase after the scheduler supplied the common epilogue"
                            )
                        })?;
                }
                if after != current_before.wrapping_add(1) {
                    return Err(format!(
                        "delegate-owned epilogue at source slot {slot} advanced phase {current_before} -> {after}, expected {}",
                        current_before.wrapping_add(1)
                    ));
                }
            }
        }
        Ok(())
    }

    fn cleanup(
        &mut self,
        _pass: SourcePass,
        _scan: u16,
        slot: u16,
        instruction: &Self::Cleanup,
        _current: &CurrentOccupant<Self::Selector>,
    ) -> std::result::Result<(), Self::Error> {
        match instruction {
            CleanupPolicy::HideInvalidSelector => {
                self.owner.hide_invalid_selector(slot)
            }
        }
    }

    fn progress(&self, _pass: SourcePass) -> Self::Progress {}

    fn record(&mut self, receipt: ScheduleReceipt<Self::Selector>) {
        #[cfg(test)]
        CF10_PRODUCTION_SCHEDULE_RECEIPTS.with(|receipts| receipts.borrow_mut().push(receipt));
        #[cfg(not(test))]
        let _ = receipt;
    }
}

impl Mc2Simulation {
    /// Run the production Level 2 entity pass through the literal source
    /// scheduler. The adapter owns phase placement, live resolution, registry
    /// selection, callback invocation, epilogue policy, and following cleanup;
    /// retained family methods own only their typed callback bodies.
    pub(crate) fn step_source_pass_with_player(
        &mut self,
        pass: u8,
        latched_command: crate::LatchedCommand,
        flight_tuning: crate::FlightTuning,
        evidence: &mut Vec<crate::StepEvidence>,
    ) -> std::result::Result<([bool; 29], Vec<u8>), (u16, String)> {
        self.step_source_pass_with_commands(pass, latched_command, flight_tuning, evidence, None)
    }

    pub(super) fn step_source_pass_with_commands(
        &mut self,
        pass: u8,
        latched_command: crate::LatchedCommand,
        flight_tuning: crate::FlightTuning,
        evidence: &mut Vec<crate::StepEvidence>,
        additional_commands: Option<[crate::LatchedCommand; sim_session::PARTICIPANT_SLOT_COUNT]>,
    ) -> std::result::Result<([bool; 29], Vec<u8>), (u16, String)> {
        self.reconcile_legacy_spell_pickup().map_err(|error| (75, error))?;
        let mut world =
            CampaignSourceScheduler::new(self, pass, latched_command, flight_tuning, evidence);
        world.additional_commands = additional_commands;
        run_update_entities(&mut world)
            .map(|_| {
                (
                    world.pass_start_class5_model_present,
                    world.pass_start_model45_building_selectors,
                )
            })
            .map_err(|error| match error {
                ScheduleError::UnknownDispatch { slot, selector, .. } => {
                    let message = match selector {
                        ResolvedSourcePlan::Unknown { message, .. } => message,
                        selector => format!("unadmitted production selector {selector:?}"),
                    };
                    (slot, message)
                }
                ScheduleError::Adapter { slot, source, .. } => (slot.unwrap_or(0), source),
                ScheduleError::ApplyNoProgress { .. } | ScheduleError::ApplyScanLimit { .. } => (
                    0,
                    "ordinary UpdateEntities unexpectedly returned an ApplyEvents error".to_owned(),
                ),
            })
    }

    /// Isolate one real shared-effect visit after the caller's source
    /// snapshot. Earlier callbacks cannot spend the captured fallback address;
    /// live selection, damage domains and the current-occupant epilogue remain
    /// the production scheduler's. This is not a complete source pass.
    #[cfg(test)]
    pub(crate) fn step_effect_source_slot_for_test(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let mut evidence = Vec::new();
        let mut world = CampaignSourceScheduler::new(
            self,
            0,
            crate::LatchedCommand::default(),
            crate::FlightTuning::CLASSIC,
            &mut evidence,
        );

        let pass = SourcePass::UpdateEntities;
        world.phase(pass, PassPhase::RebuildMemberships)?;
        let SlotResolution::Eligible(plan) = world.resolve(pass, 0, source_slot) else {
            return Err(format!(
                "source slot {source_slot} is not an admitted shared effect"
            ));
        };
        if plan.kind != VisitKind::Callback
            || plan.selector.registry_key().selector
                != (BehaviorSelector::ClassAction {
                    class: 10,
                    action: 6,
                })
                && plan.selector.registry_key().selector
                    != (BehaviorSelector::ClassAction {
                        class: 10,
                        action: 64,
                    })
                && plan.selector.registry_key().selector
                    != (BehaviorSelector::ClassAction {
                        class: 10,
                        action: 13,
                    })
        {
            return Err(format!(
                "source slot {source_slot} is not a supported shared-effect callback"
            ));
        }
        world.callback(pass, 0, source_slot, &plan.selector)?;
        let current = match world.resolve(pass, 0, source_slot) {
            SlotResolution::Inactive => CurrentOccupant::Inactive,
            SlotResolution::Eligible(plan) => CurrentOccupant::Known {
                selector: plan.selector,
                kind: plan.kind,
            },
            SlotResolution::Unknown { selector } => {
                return Err(format!(
                    "shared-effect replacement has unknown selector {selector:?}"
                ));
            }
        };
        let epilogue = plan
            .epilogue
            .as_ref()
            .ok_or_else(|| format!("shared effect {source_slot} has no source epilogue"))?;
        world.epilogue(pass, 0, source_slot, epilogue, &current)?;
        assert!(
            plan.cleanup.is_none(),
            "shared effect has no immediate source cleanup"
        );
        Ok(())
    }
}
