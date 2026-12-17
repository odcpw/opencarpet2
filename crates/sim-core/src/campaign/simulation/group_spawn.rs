use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;
use crate::native_world::{
    MANA_ATTRACTION_ACTION, MapType, Mc2DispatchEvent, Mc2Simulation, cave_features, creatures,
    late_spells, terrain_strip,
};
use crate::world::scenery::ballistic as ballistic_scenery;
use crate::{FlightProfile, FlightWorld};

impl Mc2Simulation {
    /// Consume one authored source group through remc2 `sub_4A1E0(id, 1)`.
    ///
    /// This is deliberately not a family activation transaction. The source
    /// rebuilds the allocator once, scans authored rows in numeric order, and
    /// clears every matching row after its individual constructor attempt.
    /// A later constructor failure therefore cannot restore an earlier row.
    /// Families not yet admitted by the shared campaign adapter are rejected
    /// before mutation instead of being silently skipped.
    pub(in crate::native_world) fn consume_authored_group(
        &mut self,
        pass: u8,
        producer_slot: u16,
        target_group: u16,
    ) -> std::result::Result<(), String> {
        self.publish_authored_group(pass, producer_slot, target_group, true)
    }

    pub(super) fn publish_authored_group(
        &mut self,
        pass: u8,
        producer_slot: u16,
        target_group: u16,
        consume_rows: bool,
    ) -> std::result::Result<(), String> {
        let target_group = i16::try_from(target_group)
            .map_err(|_| format!("authored group id {target_group} does not fit source i16"))?;

        // remc2 `sub_4A1E0` always rebuilds `NewEvent`'s free arena and
        // broadcasts the group through `sub_122C0` before scanning authored
        // rows. Those side effects still happen for an empty or already
        // consumed group.
        let reset_free_slots = self
            .session
            .baseline
            .arena
            .objects
            .slots
            .free_slots
            .clone();
        {
            let live = &mut self.session.state.live;
            live.ordinary
                .reclaim_for_source_boundary(&mut live.arena, &mut live.terrain)?;
            crate::native_world::creatures::dragon::prepare_retiring_dragon_rows(
                &mut live.arena,
                &mut live.terrain,
            )?;
            crate::native_world::creatures::dragon::retire_hidden_boss_dragons_at_source_boundary(&mut live.arena);
            live.arena
                .rebuild_source_arena_with_terrain(&mut live.terrain, &reset_free_slots)?;
        }
        self.session
            .state
            .live
            .core
            .runtime
            .broadcast_authored_group(target_group);

        let rows = self.session.state.live.activation.remaining_rows(
            self.session.state.live.mission.authored_features(),
            target_group,
        );
        if rows.is_empty() {
            creatures::archer::ArcherStageRuntime::rearm_model_relations(
                &mut self.session.state.live.core.runtime,
            );
            self.session.state.live.arena.finish_source_group();
            return Ok(());
        }

        crate::campaign::authored_spawn::validate_group(
            &rows,
            target_group,
            &self.session.definition,
            &self.session.state.live.mission,
            self.runtime().active_stage_variable_count(),
            self.session.replay_policy.legacy_authored_effect_tiers,
            |feature| self.authored_firefly_stage_route(feature).is_some(),
        )?;

        let mut consumed = Vec::with_capacity(rows.len());
        for feature in rows {
            // Source consumes the authored row whether NewEvent succeeds.
            self.session.state.live.activation.record_visit(
                feature.index,
                consume_rows,
                &mut consumed,
            );
            if feature.kind == 3 && (4..=11).contains(&feature.subtype) {
                let live = &mut self.session.state.live;
                let mut position = feature.world_position(0);
                position.z = live.terrain.ground_height(position);
                live.player_spawn_positions
                    .write_source_constructor(feature.subtype as u16, position);
                continue;
            }
            if feature.kind == 2
                && feature.subtype == 8
                && self.session.state.live.terrain.map_type() == MapType::Cave
            {
                // Source consumes this authored row but its Cave constructor
                // returns null without an allocation, RNG draw or StageVar.
                continue;
            }
            if feature.kind == 10 && matches!(feature.subtype, 8 | 88 | 90) {
                // Model8's enabled sub_4E750 returns null unconditionally;
                // 88/90 have null constructor pointers. All three respect
                // the caller's row-consumption flag, with no NewEvent,
                // RNG draw or carrier.
                continue;
            }
            if feature.kind == 10
                && let Some(kind) = u8::try_from(feature.subtype)
                    .ok()
                    .and_then(crate::world::effects::source_kind)
            {
                let properties = self
                    .session
                    .definition
                    .mechanic_entity_for_authored_record(feature.index)
                    .and_then(|id| {
                        self.session
                            .definition
                            .semantic_level()?
                            .entity(id)?
                            .effect()
                    })
                    .ok_or_else(|| {
                        format!(
                            "authored effect row {} has no immutable content binding",
                            feature.index
                        )
                    })?;
                if properties.kind() != kind {
                    return Err(format!(
                        "authored effect row {} has a mismatched kind",
                        feature.index
                    ));
                }
                let live = &mut self.session.state.live;
                let position =
                    feature.world_position(live.terrain.ground_height(feature.world_position(0)));
                let slot = crate::world::effects::allocate(
                    &mut live.arena,
                    &mut live.terrain,
                    properties,
                    position,
                    &self.session.definition.presentation.particles,
                )?;
                if let Some(slot) = slot {
                    if feature.subtype == 4 {
                        let row = &mut live.arena.entities[usize::from(slot)];
                        row.source_id = feature.stage_tag as u16;
                        row.record[30..32].copy_from_slice(&row.source_id.to_le_bytes());
                        let width = (feature.word_10 as i16).wrapping_shl(8);
                        row.record[88..90].copy_from_slice(&width.to_le_bytes());
                        row.record[90..92].copy_from_slice(&width.to_le_bytes());
                        row.record[92..94].copy_from_slice(&width.to_le_bytes());
                    }
                }
                // These historical auxiliary producers share the same authored
                // records. The ordinary constructor above consumes them once.
                live.activation.model1.insert(feature.index);
                live.activation.model6.insert(feature.index);
                live.activation.model13.insert(feature.index);
                live.activation.model76.insert(feature.index);
                continue;
            }
            if feature.kind == 5
                && (feature.subtype < 12 || (feature.subtype > 15 && feature.subtype != 22))
            {
                self.session
                    .state
                    .live
                    .arena
                    .increment_source_creature_population();
            }
            // Keep the constructor's actual carrier slot for sub_12100's
            // direct StageVar-reference publication below. Builder/Villager
            // sources live in HouseResident, not authored_class5 or Bee arenas.
            let mut constructed_authored_source_slot = None;
            match (feature.kind, feature.subtype) {
                (10, 67) => {
                    // sub_4A310 applies the authored spell tier after the
                    // ordinary sub_51730 constructor, before sub_58DA0.
                    let tier = crate::level_definition::GRAVITY_WELL_TIERS
                        [usize::from(feature.parameter_1)];
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = crate::world::fields::gravity::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        tier.power,
                        i32::from(tier.effect_parameter),
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (5, 12 | 13) => {
                    let live = &mut self.session.state.live;
                    constructed_authored_source_slot = construct_resident(
                        &self.session.definition,
                        &live.mission,
                        &mut live.activation,
                        &mut live.arena,
                        &mut live.terrain,
                        &mut live.core.runtime,
                        feature,
                    )?;
                }
                (2, 0) => {
                    if self.allocate_authored_tree(feature.index).is_some() {
                        self.session
                            .state
                            .live
                            .activation
                            .tree
                            .insert(feature.index);
                    }
                }
                (2, 1) => {
                    let _ = self.allocate_authored_stone_feature(feature);
                }
                (2, 2) => {
                    let properties = self
                        .session
                        .definition
                        .scenery_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .dolmen()
                        })
                        .ok_or_else(|| {
                            format!("authored Dolmen {} lacks its definition", feature.index)
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = live.ordinary.allocate_authored_dolmen(
                        &mut live.arena,
                        &mut live.terrain,
                        &self.session.definition.presentation.particles,
                        position,
                        properties,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (2, 3) => {
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = crate::world::scenery::bad_stones::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        crate::world::scenery::bad_stones::MC2_DEFAULT,
                        &self.session.definition.presentation.particles,
                    )? {
                        for stage in live.mission.authored_stage_variable_references_to(
                            feature.index,
                            live.core.runtime.active_stage_variable_count(),
                        ) {
                            if !live
                                .core
                                .runtime
                                .bind_authored_stage_variable_entity(stage, slot)
                            {
                                return Err(format!(
                                    "authored BadStone {} could not publish StageVar {stage} source slot {slot}",
                                    feature.index,
                                ));
                            }
                        }
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (2, model @ (7 | 8)) => {
                    let properties = self
                        .session
                        .definition
                        .scenery_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .ballistic_scenery()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored ballistic scenery {} lacks its definition",
                                feature.index
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    let kind = if model == 7 {
                        ballistic_scenery::BallisticKind::Model7
                    } else {
                        ballistic_scenery::BallisticKind::Model8
                    };
                    if let Some(slot) = ballistic_scenery::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        kind,
                        properties,
                        &self.session.definition.presentation.particles,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (2, model @ (4 | 5)) => {
                    let properties = self
                        .session
                        .definition
                        .scenery_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .static_scenery()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored static scenery {} lacks its definition",
                                feature.index
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    let kind = if model == 4 {
                        crate::world::scenery::static_objects::Kind::Model4
                    } else {
                        crate::world::scenery::static_objects::Kind::Model5
                    };
                    if let Some(slot) = crate::world::scenery::static_objects::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        kind,
                        properties,
                        &self.session.definition.presentation.particles,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (10, 80..=86) => {
                    let properties = self
                        .session
                        .definition
                        .mechanic_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .cave_feature()
                        });
                    let live = &mut self.session.state.live;
                    let _ = cave_features::prepare_group(
                        &mut live.arena,
                        &mut live.terrain,
                        feature,
                        &self.session.definition.presentation.particles,
                        properties,
                    )?;
                }
                (5, 2) => {
                    if let Some(source) = self.allocate_authored_bee_feature(feature) {
                        self.session
                            .state
                            .live
                            .activation
                            .bees
                            .insert(feature.index);
                        debug_assert!(
                            self.arena
                                .bee_creatures()
                                .iter()
                                .any(|row| row.source_entity_index == source.source_entity_index)
                        );
                    }
                }
                (5, 0) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let max_life = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                        .unwrap_or(1_000);
                    if let Some(source) = self
                        .session
                        .state
                        .live
                        .arena
                        .objects
                        .allocate_authored_dragon(
                            feature.index,
                            position,
                            max_life,
                            &self.session.state.live.terrain,
                        )
                    {
                        if let Some(stage) = self
                            .session
                            .state
                            .live
                            .mission
                            .authored_stage_variable_for(
                                feature,
                                self.runtime().active_stage_variable_count(),
                            )
                        {
                            let live = &mut self.session.state.live;
                            crate::native_world::creatures::dragon::bind_authored_stage_in_arena(
                                &mut live.arena,
                                &mut live.core.runtime,
                                source.source_entity_index,
                                stage.index,
                            )?;
                        }
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 1) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let max_life = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                        .ok_or_else(|| {
                            format!(
                                "authored Goat row {} lost its preflight maximum-life binding",
                                feature.index
                            )
                        })?;
                    let properties = self.session.definition.authored_goat_properties(feature.index);
                    let source = crate::campaign::creature_placements::allocate_goat(
                        &mut self.session.state.live,
                        Some(feature.index),
                        position,
                        max_life,
                        properties,
                    )?;
                    if let Some(source) = source {
                        if let Some(route) = self
                            .session
                            .state
                            .live
                            .mission
                            .authored_stage_variable_for(
                                feature,
                                self.session
                                    .state
                                    .live
                                    .core
                                    .runtime
                                    .active_stage_variable_count(),
                            )
                        {
                            let live = &mut self.session.state.live;
                            let goat = live.goats.bind_authored_route(
                                source.source_entity_index,
                                route.index,
                                &mut live.core.runtime,
                            )?;
                            live.arena.objects.sync_authored_goat_target(goat);
                        }
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 4) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let Some(max_life) = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                    else {
                        continue;
                    };
                    let live = &mut self.session.state.live;
                    if let Some(source) = crate::native_world::creatures::archer::mc2::construct_campaign_archer(
                        &mut live.arena,
                        &mut live.terrain,
                        feature.index,
                        position,
                        max_life,
                    ) {
                        self.bind_archer_authored_route(feature, source.source_entity_index);
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 15) => {
                    if self
                        .allocate_authored_castle_defender_feature(feature)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 19) => {
                    if self.allocate_authored_firefly_feature(feature)?.is_some() {
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 9) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let Some(max_life) = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                    else {
                        continue;
                    };
                    let stage_index = self
                        .session
                        .state
                        .live
                        .mission
                        .authored_stage_variable_for(
                            feature,
                            self.session
                                .state
                                .live
                                .core
                                .runtime
                                .active_stage_variable_count(),
                        )
                        .map(|stage| stage.index);
                    let live = &mut self.session.state.live;
                    if let Some(slot) = live.arena.allocate_authored_skeleton_raw(
                        feature.index,
                        position,
                        max_life,
                        stage_index,
                        &mut live.terrain,
                        &self.session.definition.presentation.particles,
                        &self.session.definition.presentation.entity_parameters
                            [usize::from(MC2_SKELETON_ASSETS.descriptor)],
                    )? {
                        live.activation.class5.insert(feature.index);
                        for stage in live.mission.authored_stage_variable_references_to(
                            feature.index,
                            live.core.runtime.active_stage_variable_count(),
                        ) {
                            if !live
                                .core
                                .runtime
                                .bind_authored_stage_variable_entity(stage, slot)
                            {
                                return Err(format!(
                                    "authored Skeleton {} could not publish StageVar {stage}",
                                    feature.index
                                ));
                            }
                        }
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (5, 14) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let max_life = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                        .ok_or_else(|| {
                            format!(
                                "authored Trader row {} lost its preflight maximum-life binding",
                                feature.index
                            )
                        })?;
                    if let Some(source) = self.session.state.live.arena.allocate_authored_trader(
                        feature.index,
                        position,
                        max_life,
                        &self.session.state.live.terrain,
                    ) {
                        self.bind_trader_authored_route(feature, source.source_entity_index);
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (5, 10) => {
                    self.allocate_authored_final_boss_feature(feature)?;
                }
                (5, 22) => {
                    self.allocate_authored_creature22_feature(feature)?;
                }
                (5, 16 | 17 | 18 | 20 | 21 | 23 | 24 | 25 | 26 | 27 | 28) => {
                    self.allocate_authored_raw_creature_feature(feature)?;
                }
                (5, 3) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let max_life = self
                        .session
                        .definition
                        .authored_creature_max_life(feature.index)
                        .map(u32::cast_signed)
                        .ok_or_else(|| {
                            format!(
                                "authored Worm row {} lost its preflight maximum-life binding",
                                feature.index
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    if creatures::worm::dynamic::construct_authored_with_body_policy(
                        &mut live.arena,
                        &mut live.terrain,
                        feature.index,
                        position,
                        max_life,
                        &self.session.definition.presentation.particles,
                        self.session.replay_policy.legacy_worm_body_health,
                    )
                    .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .class5
                            .insert(feature.index);
                    }
                }
                (10, 1) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    if self
                        .session
                        .state
                        .live
                        .arena
                        .allocate_authored_model1(
                            feature.index,
                            position,
                            &self.session.state.live.terrain,
                        )
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model1
                            .insert(feature.index);
                    }
                }
                (10, 5) => {
                    let position = feature.world_position(0);
                    let live = &mut self.session.state.live;
                    let _ = live
                        .arena
                        .allocate_authored_model5_water_splash(position, &live.terrain);
                }
                (10, 6) => {
                    if self
                        .allocate_authored_model6(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model6
                            .insert(feature.index);
                    }
                }
                (10, model @ (9 | 11 | 15 | 71)) => {
                    let properties = self
                        .session
                        .definition
                        .mechanic_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .terrain_disaster()
                        })
                        .filter(|properties| {
                            Some(properties.kind())
                                == crate::world::terrain::disasters::mc2::kind_for_model(
                                    model as u8,
                                )
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored terrain disaster {} lacks its definition",
                                feature.index
                            )
                        })?;
                    // sub_4A310 applies the physical Tremor tier after its
                    // constructor. Keep the stored constructor definition
                    // stable, and preserve any non-default typed definition.
                    let properties = if model == 71
                        && properties
                            == sim_definition::adapter::mc2_authored_terrain_disaster_definition(
                                properties.kind(),
                                feature.parameter_1,
                            )? {
                        sim_definition::adapter::mc2_grouped_terrain_disaster_definition(
                            properties.kind(),
                            feature.parameter_1,
                        )?
                    } else {
                        properties
                    };
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) =
                        crate::world::terrain::disasters::mc2::runtime::construct_defined(
                            &mut live.arena,
                            &mut live.terrain,
                            position,
                            properties,
                        )?
                    {
                        if model == 9 {
                            live.core.runtime.clear_alternate_volcano();
                        }
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (10, 13) => {
                    if self
                        .allocate_authored_model13(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model13
                            .insert(feature.index);
                    }
                }
                (10, 17) => {
                    if self.allocate_grouped_meteor(feature).is_some() {
                        self.session
                            .state
                            .live
                            .activation
                            .model17
                            .insert(feature.index);
                    }
                }
                (10, 22) => {
                    if self.allocate_grouped_wind(feature).is_some() {
                        self.session
                            .state
                            .live
                            .activation
                            .model22
                            .insert(feature.index);
                    }
                }
                (10, 25) => {
                    // sub_4A310 calls sub_4F6A0 directly at the authored
                    // terrain center. There is no projectile or parent whose
                    // ownership/tier could be inherited by this field.
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) =
                        crate::native_world::directional_spells::construct_authored_steal_mana(
                            &mut live.arena,
                            &mut live.terrain,
                            position,
                        )?
                    {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (class, model)
                    if class == u16::from(crate::world::scenery::mushrooms::SOURCE_CLASS)
                        && model == i16::from(crate::world::scenery::mushrooms::SOURCE_MODEL) =>
                {
                    let properties = self
                        .session
                        .definition
                        .scenery_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .mushroom()
                        })
                        .ok_or_else(|| {
                            format!("authored mushroom {} lacks its definition", feature.index)
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    crate::world::scenery::mushrooms::construct(
                        self.session.definition.profile == FlightProfile::CAVE,
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        crate::world::scenery::mushrooms::Definition {
                            minimum_life: properties.minimum_life,
                            life_variation: properties.life_variation,
                        },
                        &self.session.definition.presentation.particles,
                    )?;
                }
                (10, 33) => {
                    let properties = self
                        .session
                        .definition
                        .mechanic_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .field()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored timed controller {} lacks its field definition",
                                feature.index,
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    crate::world::fields::timed::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        None,
                        properties,
                    )?;
                }
                (10, 35) => {
                    // The enabled source constructor is only NewEvent. It
                    // returns a blank class0 slot, not a transport/follower.
                    let live = &mut self.session.state.live;
                    let _ = crate::world::fields::timed::construct_blank(
                        &mut live.arena,
                        &mut live.terrain,
                    );
                }
                (10, 34) => {
                    let properties = self
                        .session
                        .definition
                        .mechanic_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .field()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored transport {} lacks its field definition",
                                feature.index
                            )
                        })?;
                    let particle = self
                        .session
                        .definition
                        .presentation
                        .particles
                        .get(usize::from(crate::world::fields::transport::PARTICLE))
                        .copied()
                        .ok_or_else(|| "transport requires retained particle 223".to_owned())?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    crate::world::fields::transport::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        properties,
                        particle,
                    )?;
                }
                (10, 36) => {
                    let properties = self
                        .session
                        .definition
                        .mechanic_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .field()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored Skeleton controller {} lacks its field definition",
                                feature.index
                            )
                        })?;
                    let crate::level_definition::FieldDefinition::SkeletonSummon {
                        particle_index,
                        ..
                    } = properties
                    else {
                        return Err("Skeleton controller lacks its typed properties".into());
                    };
                    let particle = self
                        .session
                        .definition
                        .presentation
                        .particles
                        .get(usize::from(particle_index))
                        .copied()
                        .ok_or_else(|| {
                            format!("Skeleton controller needs particle {particle_index}")
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    crate::world::fields::skeleton_summon::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        properties,
                        particle,
                    )?;
                }
                (class, model)
                    if (class, model) == {
                        let binding = sim_definition::adapter::REWARD_JAR_SOURCE_BINDING;
                        (u16::from(binding.class), i16::from(binding.model))
                    } =>
                {
                    let properties = self
                        .session
                        .definition
                        .item_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .reward_jar()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored reward jar {} lacks its typed properties",
                                feature.index
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = crate::world::items::reward_source::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        properties,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (10, 39) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    if self
                        .session
                        .state
                        .live
                        .arena
                        .allocate_authored_model39(feature.index, producer_slot, position)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model39
                            .insert(feature.index);
                    }
                }
                (10, 45) => {
                    if feature.parameter_1 == u16::from(crate::house::AUTHORED_HOUSE_BUILDING_INDEX)
                        && (13..=32).contains(&feature.activation_group)
                    {
                        let _ = self.allocate_level_one_authored_house(feature);
                        continue;
                    }
                    if self.allocate_authored_vault(feature).is_some() {
                        self.session
                            .state
                            .live
                            .activation
                            .model45
                            .insert(feature.index);
                    }
                }
                (10, 54) => {
                    if self
                        .allocate_mana_attraction_field(
                            feature.index,
                            MANA_ATTRACTION_ACTION,
                        )
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .mana_attraction
                            .insert(feature.index);
                    }
                }
                (10, 57) => {
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = late_spells::allocate_authored_sphere(
                        &mut live.arena,
                        &mut live.terrain,
                        &self.session.definition.presentation.particles,
                        position,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (10, 58) => {
                    if self
                        .allocate_authored_model53(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model53
                            .insert(feature.index);
                    }
                }
                (10, 59) => {
                    if self
                        .allocate_authored_model59(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model59
                            .insert(feature.index);
                    }
                }
                (10, 63) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let live = &mut self.session.state.live;
                    let _ = terrain_strip::allocate_close_trigger(
                        &mut live.arena,
                        &mut live.terrain,
                        feature.index,
                        position,
                    );
                }
                (10, 64) => {
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) =
                        crate::world::terrain::disasters::mc2::runtime::construct_marker(
                            &mut live.arena,
                            &mut live.terrain,
                            position,
                            64,
                        )?
                    {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (10, 76) => {
                    if self
                        .allocate_authored_model76(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model76
                            .insert(feature.index);
                    }
                }
                (11, model @ (0..=15 | 18..=31 | 33..=44)) => {
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    let word_10 = self
                        .session
                        .definition
                        .authored_switch_overlap_extent(feature.index)
                        .and_then(|extent| i16::try_from(extent).ok())
                        .or_else(|| i16::try_from(feature.word_10).ok());
                    let Some(word_10) = word_10 else {
                        self.push_dispatch_effect(Mc2DispatchEvent::Error {
                            pass,
                            source_slot: producer_slot,
                            message: format!(
                                "authored switch row {} has no valid semantic overlap extent",
                                feature.index
                            ),
                        });
                        continue;
                    };
                    if self
                        .session
                        .state
                        .live
                        .arena
                        .allocate_authored_switch_producer(
                            feature.index,
                            u8::try_from(model).expect("authored switch model fits u8"),
                            u16::try_from(feature.stage_tag).unwrap_or_default(),
                            word_10,
                            position,
                            &self.session.state.live.terrain,
                        )
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .switch_producers
                            .insert(feature.index);
                        if model == 31 {
                            self.session
                                .state
                                .live
                                .core
                                .runtime
                                .request_secret_announcement();
                        }
                    }
                }
                (11, model @ (16 | 17)) => {
                    let target_group = u16::try_from(feature.stage_tag)
                        .expect("authored countdown target was preflighted");
                    let word_10 = i16::try_from(feature.word_10)
                        .expect("authored countdown word_10 was preflighted");
                    let position = feature.world_position(
                        self.canonical_terrain()
                            .ground_height(feature.world_position(0)),
                    );
                    if self
                        .session
                        .state
                        .live
                        .arena
                        .allocate_authored_switch_producer(
                            feature.index,
                            u8::try_from(model).expect("authored countdown model fits u8"),
                            target_group,
                            word_10,
                            position,
                            &self.session.state.live.terrain,
                        )
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .switch_producers
                            .insert(feature.index);
                    }
                }
                (11, 32) => {
                    if self
                        .allocate_authored_model32(feature.index)
                        .is_some()
                    {
                        self.session
                            .state
                            .live
                            .activation
                            .model32
                            .insert(feature.index);
                    }
                }
                (14, 1) => {
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = terrain_strip::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        feature.parameter_1 as i8,
                        i32::from(feature.parameter_2),
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                (14, 2) => {
                    let definition = &self.session.definition;
                    let properties = if let Some(level) = definition.semantic_level() {
                        definition
                            .mechanic_entity_for_authored_record(feature.index)
                            .and_then(|id| level.entity(id))
                            .and_then(|entity| entity.cave_corridor())
                            .ok_or_else(|| {
                                format!(
                                    "authored cave corridor {} has no typed geometry binding",
                                    feature.index
                                )
                            })?
                    } else {
                        use crate::level_definition::CorridorOrientation;
                        sim_definition::adapter::cave_corridor_definition(
                            if feature.parameter_1 != 0 {
                                CorridorOrientation::AlongX
                            } else {
                                CorridorOrientation::AlongY
                            },
                            feature.parameter_3 as i16,
                        )
                    };
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    let _ = terrain_strip::cave_corridors::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        properties,
                    );
                }
                (class, model)
                    if (class, model) == {
                        let binding = sim_definition::adapter::PASSIVE_ITEM_SOURCE_BINDING;
                        (u16::from(binding.class), i16::from(binding.model))
                    } =>
                {
                    let properties = self
                        .session
                        .definition
                        .item_entity_for_authored_record(feature.index)
                        .and_then(|id| {
                            self.session
                                .definition
                                .semantic_level()?
                                .entity(id)?
                                .passive_item()
                        })
                        .ok_or_else(|| {
                            format!(
                                "authored passive item {} lacks its typed properties",
                                feature.index
                            )
                        })?;
                    let live = &mut self.session.state.live;
                    let position = feature
                        .world_position(live.terrain.ground_height(feature.world_position(0)));
                    if let Some(slot) = crate::world::items::construct(
                        &mut live.arena,
                        &mut live.terrain,
                        position,
                        properties,
                        &self.session.definition.presentation.particles,
                    )? {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                        live.activation.class14.insert(feature.index);
                    }
                }
                (14, 3 | 4 | 5) => {
                    if let Some(source) = self.allocate_authored_class14(feature.index) {
                        self.session
                            .state
                            .live
                            .core
                            .runtime
                            .bind_authored_stage_entity(feature.index, source.source_entity_index);
                        self.session
                            .state
                            .live
                            .activation
                            .class14
                            .insert(feature.index);
                        debug_assert!(
                            self.arena
                                .authored_class14()
                                .iter()
                                .any(|row| row.source_entity_index == source.source_entity_index)
                        );
                    }
                }
                (15, 0 | 1 | 2..=22 | 23 | 24 | 25) => {
                    let live = &mut self.session.state.live;
                    if let Some(slot) = live
                        .materialize_group_spell(
                            feature,
                            &self.session.definition.presentation.particles,
                        )
                        .map_err(|error| error.to_string())?
                    {
                        live.core
                            .runtime
                            .bind_authored_stage_entity(feature.index, slot);
                    }
                }
                _ => {
                    return Err(format!(
                        "authored group {target_group} has no publisher for preflighted constructor {}/{} at row {}",
                        feature.kind, feature.subtype, feature.index,
                    ));
                }
            }
            if feature.kind == 5 {
                let live = &mut self.session.state.live;
                publish_creature_references(
                    &live.arena,
                    &live.mission,
                    &mut live.core.runtime,
                    feature,
                    constructed_authored_source_slot,
                )?;
            }
        }
        creatures::archer::ArcherStageRuntime::rearm_model_relations(
            &mut self.session.state.live.core.runtime,
        );
        self.session.state.live.arena.finish_source_group();
        self.push_dispatch_effect(Mc2DispatchEvent::AuthoredGroupActivated {
            pass,
            source_slot: producer_slot,
            group: target_group.cast_unsigned(),
            authored_indices: consumed.into_boxed_slice(),
        });
        Ok(())
    }
}

/// Publish the source carrier and all StageVar references only after the
/// family constructor has run. Residents may supply their slot directly;
/// other families expose it through their ordinary arena records.
fn publish_creature_references(
    arena: &crate::campaign::source_arena::SourceArena,
    mission: &crate::mission_content::MissionContentSession,
    runtime: &mut crate::native_world::RuntimeSnapshot,
    feature: crate::mission_content::authored_feature::AuthoredFeature,
    constructed_slot: Option<u16>,
) -> Result<(), String> {
    let source_slot = constructed_slot
        .or_else(|| {
            arena
                .authored_class5()
                .iter()
                .find(|source| source.active && source.authored_index == feature.index)
                .map(|source| source.source_entity_index)
        })
        .or_else(|| {
            arena.bee_creatures().iter().find_map(|source| {
                (source.active
                    && source.origin
                        == crate::native_world::BeeCreatureOrigin::AuthoredRecord {
                            authored_index: feature.index,
                        })
                .then_some(source.source_entity_index)
            })
        });
    if let Some(source_slot) = source_slot {
        for stage in mission.authored_stage_variable_references_to(
            feature.index,
            runtime.active_stage_variable_count(),
        ) {
            if !runtime.bind_authored_stage_variable_entity(stage, source_slot) {
                return Err(format!(
                    "authored creature {} could not publish StageVar {stage} source slot {source_slot}",
                    feature.index
                ));
            }
        }
        runtime.bind_authored_stage_entity(feature.index, source_slot);
    }
    Ok(())
}

/// Construct and bind an authored Builder or Villager from the same family
/// state used by their ordinary scheduled callbacks.
fn construct_resident(
    definition: &crate::campaign::state::CampaignDefinition,
    mission: &crate::mission_content::MissionContentSession,
    activation: &mut crate::campaign::authored_spawn::GroupActivation,
    arena: &mut crate::campaign::source_arena::SourceArena,
    terrain: &mut crate::native_world::SessionTerrain,
    runtime: &mut crate::native_world::RuntimeSnapshot,
    feature: crate::mission_content::authored_feature::AuthoredFeature,
) -> Result<Option<u16>, String> {
    let defaults = if feature.subtype == 12 {
        crate::level_definition::BUILDER_CLASS_PROPERTIES
    } else {
        crate::level_definition::VILLAGER_CLASS_PROPERTIES
    };
    let max_life = definition
        .authored_creature_max_life(feature.index)
        .unwrap_or(defaults.max_life as u32);
    let stage_index = mission
        .authored_stage_variable_for(feature, runtime.active_stage_variable_count())
        .map(|stage| stage.index);
    let slot = crate::campaign::authored_spawn::construct(
        arena,
        terrain,
        runtime,
        feature,
        max_life,
        stage_index,
    )?;
    if let Some(slot) = slot {
        if let Some(class) = definition.authored_creature_class(feature.index) {
            arena.bind_authored_settlement_origin(slot, class.family(), feature.index)?;
        }
        runtime.bind_authored_stage_entity(feature.index, slot);
        activation.class5.insert(feature.index);
    }
    Ok(slot)
}
