use crate::FlightWorld;
use crate::campaign::state::CanonicalRuntimeState;
use crate::level_definition::CreatureKind;
use crate::native_world::{
    AuthoredFeature, BeeCreatureRuntime, ImportedCreature, Mc2Simulation,
    MissionContentSession, RuntimeRelation, creatures, };

impl Mc2Simulation {
    pub(super) fn allocate_authored_creature22_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> std::result::Result<Option<u16>, String> {
        let stage = self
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
            .map(|s| s.index);
        let max_life = self
            .session
            .definition
            .authored_creature_max_life(feature.index)
            .map(u32::cast_signed)
            .ok_or_else(|| format!("model22 record {} lost semantic health", feature.index))?;
        let length = u8::try_from(feature.parameter_1)
            .map_err(|_| format!("model22 record {} has invalid length", feature.index))?;
        let live = &mut self.session.state.live;
        let position =
            feature.world_position(live.terrain.ground_height(feature.world_position(0)));
        let slot = crate::campaign::creature_placements::allocate_creature22(
            live, &self.session.definition.presentation, position, max_life, length, stage,
            feature.index,
        )?;
        if let Some(slot) = slot {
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
                        "model22 record {} StageVar {stage} bind failed",
                        feature.index
                    ));
                }
            }
            live.core
                .runtime
                .bind_authored_stage_entity(feature.index, slot);
            live.activation.class5.insert(feature.index);
        }
        Ok(slot)
    }

    pub(super) fn allocate_authored_final_boss_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> std::result::Result<Option<u16>, String> {
        let feature_byte = self.session.definition.source_terrain_graphics_flags() as u8;
        if feature_byte & creatures::creature_10::SOURCE_FEATURE_MASK == 0 {
            return Ok(None);
        }
        let target_stages = self
            .session
            .definition
            .authored_creature_target_stages(feature.index);
        let max_life = self
            .session
            .definition
            .authored_creature_max_life(feature.index)
            .map(u32::cast_signed)
            .unwrap_or(creatures::creature_10::SOURCE_INITIAL_LIFE);
        let live = &mut self.session.state.live;
        if target_stages.iter().any(|&(index, kind)| {
            !live.core.runtime.stages.get(index).is_some_and(|stage| {
                stage.kind == kind
                    && stage.relation == RuntimeRelation::AuthoredFeature(feature.index)
            })
        }) {
            return Err(format!(
                "final boss record {} has a missing or mismatched authored target stage",
                feature.index
            ));
        }
        let position =
            feature.world_position(live.terrain.ground_height(feature.world_position(0)));
        let slot = creatures::creature_10::mc2::allocate_authored(
            &mut live.arena,
            &mut live.core.runtime,
            &mut live.terrain,
            &self.session.definition.presentation.particles,
            position,
            max_life,
            feature_byte,
        )?;
        if let Some(slot) = slot {
            let handle = live
                .arena
                .handle(slot)
                .ok_or_else(|| format!("final boss record {} lost slot {slot}", feature.index))?;
            if !live.arena.bind_raw_creature_origin(
                handle,
                CreatureKind::FinalBoss,
                crate::campaign::source_arena::CreatureRootOrigin::AuthoredRecord {
                    authored_record: feature.index,
                },
            ) {
                return Err(format!(
                    "final boss record {} lost its source identity",
                    feature.index
                ));
            }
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
                        "final boss record {} StageVar {stage} bind failed",
                        feature.index
                    ));
                }
            }
            let bound = live
                .core
                .runtime
                .bind_authored_stage_entity(feature.index, slot);
            if !target_stages.is_empty()
                && (bound == 0
                    || target_stages.iter().any(|&(index, kind)| {
                        !live.core.runtime.stages.get(index).is_some_and(|stage| {
                            stage.kind == kind
                                && stage.relation
                                    == if kind == 6 {
                                        RuntimeRelation::LiveEntityIndex(slot)
                                    } else {
                                        RuntimeRelation::LiveEntity(slot)
                                    }
                        })
                    }))
            {
                return Err(format!(
                    "final boss record {} did not bind its authored target stages",
                    feature.index
                ));
            }
            live.activation.class5.insert(feature.index);
        }
        Ok(slot)
    }

    pub(super) fn allocate_authored_raw_creature_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> std::result::Result<Option<u16>, String> {
        let stage = self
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
            .map(|s| s.index);
        let max_life = self
            .session
            .definition
            .authored_creature_max_life(feature.index)
            .map(u32::cast_signed)
            .ok_or_else(|| format!("creature record {} lost semantic health", feature.index))?;
        let live = &mut self.session.state.live;
        let position =
            feature.world_position(live.terrain.ground_height(feature.world_position(0)));
        let kind = u8::try_from(feature.subtype).ok()
            .and_then(crate::campaign::mc2_level_definition::Mc2LevelDefinition::creature_for_model)
            .ok_or_else(|| format!("invalid authored creature model {}", feature.subtype))?;
        let slot = crate::campaign::creature_placements::allocate_raw_creature(
            live, &self.session.definition.presentation, kind, position, max_life, stage,
            feature.index,
            self.session.definition.authored_creature_class(feature.index)
                .and_then(sim_definition::authored_class::AuthoredCreatureClass::ground_properties),
        )?;
        if let Some(slot) = slot {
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
                        "creature record {} StageVar {stage} bind failed",
                        feature.index
                    ));
                }
            }
            live.core
                .runtime
                .bind_authored_stage_entity(feature.index, slot);
            live.activation.class5.insert(feature.index);
        }
        Ok(slot)
    }

    pub(super) fn allocate_authored_castle_defender_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> Option<u16> {
        let terrain = &self.session.state.live.terrain;
        let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
        let max_life = self
            .session
            .definition
            .authored_creature_max_life(feature.index)?
            .cast_signed();
        let actor = self
            .session
            .state
            .live
            .arena
            .objects
            .allocate_campaign_castle_defender(feature.index, position, max_life)?;
        if let Some(stage) = self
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
            crate::native_world::creatures::creature_15::mc2::bind_authored_route(
                &mut live.arena,
                &mut live.core.runtime,
                actor.source_entity_index,
                stage.index,
            );
        }
        Some(actor.source_entity_index)
    }

    pub(super) fn authored_firefly_stage_route(&self, feature: AuthoredFeature) -> Option<u8> {
        let live = &self.session.state.live;
        authored_firefly_stage_route(&live.core, &live.mission, feature)
    }

    pub(super) fn allocate_authored_firefly_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> std::result::Result<Option<ImportedCreature>, String> {
        let route = self.authored_firefly_stage_route(feature);
        if route.is_none()
            && self
                .session
                .state
                .live
                .mission
                .authored_stage_variable_for(
                    feature,
                    self.runtime().active_stage_variable_count(),
                )
                .is_some()
        {
            return Ok(None);
        }
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let Some(max_life) = self
            .session
            .definition
            .authored_creature_max_life(feature.index)
        else {
            return Ok(None);
        };
        let live = &mut self.session.state.live;
        // GenerateEvents constructs before sub_12100 binds and thins a route.
        // Failed allocation must leave the shared StageVar counter unchanged.
        let Some(source) = live.arena.allocate_authored_firefly_unbound(
            feature.index,
            position,
            max_life,
            &live.terrain,
        ) else {
            return Ok(None);
        };
        if let Some(index) = route {
            crate::native_world::creatures::firefly::bind_authored_stage_in_arena(
                &mut live.arena,
                &mut live.core.runtime,
                source.source_entity_index,
                index,
            )?;
        }
        live.arena
            .objects
            .authored_class5()
            .iter()
            .find(|row| row.source_entity_index == source.source_entity_index)
            .copied()
            .map(Some)
            .ok_or_else(|| {
                format!(
                    "authored Firefly {} lost its constructed source",
                    feature.index
                )
            })
    }

    pub(in crate::native_world) fn allocate_authored_bee_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> Option<BeeCreatureRuntime> {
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
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let max_life = self
            .session
            .definition
            .authored_creature_max_life(feature.index)
            .and_then(|value| i32::try_from(value).ok())?;
        let live = &mut self.session.state.live;
        let source = creatures::bee::mc2::allocate_authored(
            &mut live.arena,
            &mut live.terrain,
            feature.index,
            position,
            max_life,
        )?;
        if let Some(index) = stage_index {
            let live = &mut self.session.state.live;
            creatures::bee::mc2::bind_authored_route(
                &mut live.arena,
                &mut live.core.runtime,
                source.source_entity_index,
                index,
            );
        }
        let offset = self
            .session
            .definition
            .presentation
            .particles
            .get(3)?
            .rotation_speed
            / 2;
        let policy = self.session.definition.authored_bee_policy(feature.index);
        creatures::bee::mc2::bind_placed_profile(
            &mut self.session.state.live.arena,
            source.source_entity_index,
            offset as i16,
            policy,
        )
    }

    /// Materialize one authored Day Bee row through remc2's class-5/model-2
    /// constructor. Mission activation owns the producer/group predicate;
    /// this seam performs the source-arena allocation and exact defaults.
    pub fn allocate_authored_bee(
        &mut self,
        authored_index: u16,
    ) -> Option<BeeCreatureRuntime> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index
                    && feature.kind == 5
                    && feature.subtype == 2
                    && matches!(feature.activation_group, 4 | 17 | 21 | 29)
            })?;
        self.allocate_authored_bee_feature(feature)
    }
}

fn authored_firefly_stage_route(
    core: &CanonicalRuntimeState,
    mission: &MissionContentSession,
    feature: AuthoredFeature,
) -> Option<u8> {
    if feature.kind != 5 || feature.subtype != i16::from(crate::native_world::creatures::firefly::FIREFLY_MODEL) {
        return None;
    }
    let stage_var = mission
        .authored_stage_variable_for(feature, core.runtime.active_stage_variable_count())?;
    if !matches!(stage_var.kind, 1..=9) {
        return None;
    }
    let runtime_stage_var = core
        .runtime
        .stage_variables
        .get(usize::from(stage_var.index))?;
    if runtime_stage_var.kind != i8::try_from(stage_var.kind).expect("StageVar kind fits i8")
        || (matches!(stage_var.kind, 1 | 2 | 6)
            && !matches!(runtime_stage_var.relation, RuntimeRelation::AxisScalar(_)))
    {
        return None;
    }
    Some(stage_var.index)
}
