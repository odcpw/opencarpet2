//! Bind live building, item, switch, and scenery visits to their package definitions.
use crate::campaign::dispatch::ExistingHandler;
use crate::native_world::countdown_switch;

use super::SourceRoute;
use crate::Position;
use crate::campaign::{source_arena::SourceArena, state::CampaignDefinition, world_placements};
use crate::level_definition::ObjectiveCondition;
use crate::level_definition::{
    BuildingKind, ItemKind, LevelEntityKind, MechanicKind, SceneryKind, SpellKind, SwitchKind,
};
use crate::native_world::{
    LEVEL2_OBJECTIVE_POINT_RADIUS, LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX, EconomyEvent,
    PlayerSnapshot, RuntimeRelation, RuntimeSnapshot, source_target,
};
use crate::native_world::{
    ArenaCursorRow, ArenaObjectKind, SettlementState,
};
use crate::{
    house::HouseState,
    mission_content::authored_feature::AuthoredFeature,
    native_world::SessionTerrain,
};

pub(super) fn scenery(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
) -> Option<SceneryKind> {
    if let Some(LevelEntityKind::Scenery(kind)) =
        world_placements::kind_for_slot(definition.semantic_level(), arena, source_slot)
    {
        return Some(kind);
    }
    arena
        .authored_trees()
        .iter()
        .find(|source| source.active && source.source_entity_index == source_slot)
        .and_then(|source| definition.scenery_for_authored_record(source.authored_index))
        .or_else(|| {
            arena
                .objects
                .authored_class14()
                .iter()
                .find(|source| source.active && source.source_entity_index == source_slot)
                .and_then(|source| definition.scenery_for_authored_record(source.authored_index))
        })
        .or_else(|| {
            // Initial package bindings belong to the original occupant.
            // A reclaimed mushroom slot can now contain a live creature
            // or projectile with a different semantic identity.
            (arena.slot_generation(source_slot) == 0)
                .then(|| definition.scenery_for_initial_source_slot(source_slot))
                .flatten()
        })
        .or_else(|| {
            let row = arena.entities.get(usize::from(source_slot))?;
            row.active.then_some(())?;
            crate::campaign::mc2_level_definition::Mc2LevelDefinition::scenery_for_reset_selector(
                row.class,
                u16::from(row.model),
                row.action,
            )
            .filter(|kind| *kind == SceneryKind::StaticObject)
        })
}

pub(super) fn item(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
) -> Option<ItemKind> {
    if let Some(LevelEntityKind::Item(kind)) =
        world_placements::kind_for_slot(definition.semantic_level(), arena, source_slot)
    {
        return Some(kind);
    }
    arena
        .objects
        .authored_class14()
        .iter()
        .find(|source| source.active && source.source_entity_index == source_slot)
        .and_then(|source| definition.item_for_authored_record(source.authored_index))
        .or_else(|| {
            let source = arena.entities.get(usize::from(source_slot))?;
            if crate::world::items::is_experience_scroll(source) && arena.slot_generation(source_slot) == 0 {
                return definition.initial_experience_scroll_award(source_slot).map(|_| ItemKind::ExperienceScroll);
            }
            let binding = sim_definition::adapter::PASSIVE_ITEM_SOURCE_BINDING;
            (source.active
                && (source.class, source.model, source.action)
                    == (binding.class, binding.model, binding.action))
                .then_some(ItemKind::PassiveItem)
        })
}

pub(super) fn spell(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
) -> Option<SpellKind> {
    arena
        .objects
        .spell_pickups()
        .iter()
        .find(|source| source.active && source.source_entity_index == source_slot)
        .and_then(|source| definition.spell_for_authored_record(source.authored_index))
}

pub(super) fn building(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
    ordinary: &SettlementState,
    route: SourceRoute,
) -> Option<BuildingKind> {
    match route {
        SourceRoute::House => definition
            .building_for_initial_source_slot(source_slot)
            .or_else(|| {
                arena
                    .objects
                    .authored_house_record(source_slot)
                    .and_then(|record| definition.building_for_authored_record(record))
            })
            .or_else(|| {
                ordinary
                    .houses()
                    .iter()
                    .any(|house| house.active && house.entity_index == source_slot)
                    .then_some(BuildingKind::House)
            }),
        SourceRoute::Dynamic(ArenaCursorRow {
            kind: ArenaObjectKind::AuthoredModel45,
            ..
        }) => arena
            .objects
            .authored_model45()
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .and_then(|source| definition.building_for_authored_record(source.authored_index)),
        _ => None,
    }
}

pub(super) fn switch(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
) -> Option<SwitchKind> {
    arena
        .objects
        .authored_model32()
        .iter()
        .find(|source| source.active && source.source_entity_index == source_slot)
        .and_then(|source| definition.switch_for_authored_record(source.authored_index))
        .or_else(|| {
            arena
                .objects
                .authored_switch_producers()
                .iter()
                .find(|source| source.active && source.source_entity_index == source_slot)
                .and_then(|source| definition.switch_for_authored_record(source.authored_index))
        })
        .or_else(|| {
            (arena.objects.slot_generation(source_slot) == 0)
                .then(|| definition.switch_for_initial_source_slot(source_slot))
                .flatten()
        })
}

pub(super) fn mechanic(
    definition: &CampaignDefinition,
    arena: &SourceArena,
    source_slot: u16,
) -> Option<MechanicKind> {
    arena
        .objects
        .authored_switch_producers
        .iter()
        .find(|source| source.source_entity_index == source_slot)
        .and_then(|source| definition.mechanic_for_authored_record(source.authored_index))
        .or_else(|| definition.mechanic_for_initial_source_slot(source_slot))
}

pub(super) fn construct_house(
    feature: AuthoredFeature,
    definition: &CampaignDefinition,
    arena: &mut SourceArena,
    terrain: &SessionTerrain,
    ordinary: &mut SettlementState,
) -> Option<u16> {
    if (feature.kind, feature.subtype) != (10, 45)
        || !(13..=32).contains(&feature.activation_group)
        || feature.parameter_1 != u16::from(crate::house::AUTHORED_HOUSE_BUILDING_INDEX)
    {
        return None;
    }
    construct_grouped_house(
        arena, terrain, ordinary, feature.index, feature.parameter_2 as u8,
        feature.world_position(0),
        definition.authored_house_life_mana_scalar(feature.index)?,
        definition.authored_house_construction_visits(feature.index)?,
    )
}

/// The retained settlement House template and its ordinary construction lifecycle.
pub(super) fn construct_grouped_house(
    arena: &mut SourceArena,
    terrain: &SessionTerrain,
    ordinary: &mut SettlementState,
    authored_record: u16,
    reward_group: u8,
    position: Position,
    life_mana_scalar: u16,
    construction_visits: u16,
) -> Option<u16> {
    let selector = crate::house::AUTHORED_HOUSE_BUILDING_INDEX;
    let footprint = ordinary.house_build_footprints.get(&selector)?;
    let dimensions = [footprint.width, footprint.height];
    let position = crate::house::authored_house_position(position, Some(terrain), dimensions);
    let mut parameter = *ordinary.house_parameters.get(&selector)?;
    parameter.life_mana_scalar = life_mana_scalar;
    let (source_slot, entity_rng) = arena.objects.allocate_authored_house_slot(authored_record, position)?;
    let house = HouseState::authored_construction(
        source_slot,
        entity_rng,
        reward_group,
        position,
        parameter,
        construction_visits,
        dimensions,
    );
    if ordinary.houses.insert_builder_house(house).is_err() {
        arena.objects.rollback_authored_house_slot(source_slot);
        return None;
    }
    Some(source_slot)
}

/// Source objective progression reads frozen pass membership and projects its results into the live runtime.
pub(super) struct ObjectivePass<'a> {
    pub definition: &'a CampaignDefinition,
    pub arena: &'a SourceArena,
    pub players: &'a [PlayerSnapshot],
    pub runtime: &'a mut RuntimeSnapshot,
    pub selected_stage: &'a mut u8,
    pub targets: source_target::Context<'a>,
    pub human_slots: Option<&'a [usize]>,
    pub coop_participants: Option<&'a [(usize, u16, crate::Position)]>,
    pub coop_castle_mana: Option<i64>,
    pub frame: u8,
}

impl ObjectivePass<'_> {
    pub(super) fn advance(
        self,
        present_creatures: &[bool; 29],
        building_selectors: &[u8],
    ) -> Result<(), String> {
        // Offline source objectives visit row zero and resolve its actor
        // through the package's local slot. Lockstep evaluates each admitted
        // human's row against that human's own current actor.
        let slots = if self.coop_participants.is_some() {
            &[0][..]
        } else {
            self.human_slots.unwrap_or(&[0])
        };
        let stage_count = usize::from(self.runtime.stage_index).min(self.runtime.stages.len());
        for &source_player_slot in slots {
            let player_slot = if self.human_slots.is_some() {
                source_player_slot
            } else {
                usize::from(self.runtime.local_player_slot)
            };
            let player_entity_index = self.players.get(player_slot)
                .ok_or_else(|| format!("objective player slot {player_slot} is missing"))?
                .entity_index;
            let linked_player = source_target::read(self.arena, self.targets, player_entity_index)?
                .filter(|player| player.active && player.class == 3 && matches!(player.model, 0 | 1));
            let player_position = linked_player.map(|player| player.position);
            let reached = |x: i32, y: i32| {
                let overlaps = |position: crate::Position| {
                    (x - i32::from(position.x as i16)).abs() <= LEVEL2_OBJECTIVE_POINT_RADIUS
                        && (y - i32::from(position.y as i16)).abs() <= LEVEL2_OBJECTIVE_POINT_RADIUS
                };
                if let Some(allies) = self.coop_participants {
                    allies.iter().any(|&(_, _, position)| overlaps(position))
                } else {
                    player_position.is_some_and(overlaps)
                }
            };
            let castle_mana_at_least = |required_percent: i32| {
                let economy = &self.arena.objects;
                let denominator = economy.owner_mana_global();
                if let Some(mana) = self.coop_castle_mana {
                    return denominator > 0
                        && 100 * mana >= i64::from(required_percent) * i64::from(denominator);
                }
                linked_player.is_some() && denominator > 0
                    && economy.castle_for_owner(player_entity_index).is_some_and(|castle| {
                        100_i32 * economy.owner_mana_aggregate(player_entity_index)
                            .saturating_add(castle.mana) / denominator >= required_percent
                    })
            };

            let objective_index = source_player_slot;
            let Some(objective) = self.runtime.objectives.get(objective_index).copied() else {
                continue;
            };
            if objective.done != 0 {
                self.runtime
                    .consume_objective_done_pause_for(objective_index);
                continue;
            }
            if objective.is_level_end != 0 {
                continue;
            }
            let other_players_banished = if self.coop_participants.is_some() {
                self.players.iter()
                    .filter(|player| player.is_ai && player.entity_index != 0)
                    .all(|player| player.objective_player_state() == Some(0))
            } else if self.human_slots.is_some() {
                self.players.iter()
                    .filter(|player| usize::from(player.slot) != source_player_slot && player.entity_index != 0)
                    .all(|player| player.objective_player_state() == Some(0))
            } else {
                crate::campaign::objectives::all_other_players_banished(
                    source_player_slot,
                    self.runtime.player_count,
                    self.players.iter().map(|player| player.objective_player_state()),
                )
            };
            let mut completed = Vec::new();
            let mut mana_goal_percent = self.runtime.mana_goal_percent;
            for stage_index in 0..stage_count {
                // sub_58F00 consumes this saved source flag before checking
                // whether the ordinary stage selector is open.
                if self.runtime.consume_pending_stage_completion(stage_index)? {
                    completed.push(stage_index);
                    continue;
                }
                if objective.stage_selectors[stage_index] != 1 {
                    continue;
                }
                let Some(stage) = self.runtime.stages.get(stage_index) else {
                    continue;
                };
                let semantic_objective = self
                    .definition
                    .semantic_level()
                    .and_then(|level| level.objectives().get(stage_index))
                    .map(|objective| (objective.id().clone(), objective.condition()));
                let mana_threshold = match &semantic_objective {
                    Some((_, ObjectiveCondition::CastleManaPercent(percent))) => {
                        Some(*percent as i16)
                    }
                    None if stage.kind == 0 => match stage.relation {
                        RuntimeRelation::Scalar(percent) => Some(percent as i16),
                        _ => None,
                    },
                    _ => None,
                };
                let delivered = |stage, slot| {
                    let delivered_by = |entity| {
                        crate::campaign::objectives::delivery_collection::delivered_entity_in_arena(
                            stage, slot, entity, self.arena, self.targets,
                        )
                    };
                    if let Some(allies) = self.coop_participants {
                        allies.iter().try_fold(false, |achieved, &(_, entity, _)| {
                            if achieved { Ok(true) } else { delivered_by(entity) }
                        })
                    } else {
                        Ok(linked_player.is_some() && delivered_by(player_entity_index)?)
                    }
                };
                let collected = |slot| {
                    let owner_slots = if self.coop_participants.is_some() {
                        self.human_slots.unwrap_or(&[0])
                    } else {
                        std::slice::from_ref(&source_player_slot)
                    };
                    owner_slots.iter().any(|&owner| {
                        self.runtime.collected_entity_indices_for_player(owner).is_some_and(|indices| {
                            crate::campaign::objectives::delivery_collection::collected_entity_at_current_stage(
                                stage, stage_index, objective.text_selector, slot, indices,
                            )
                        })
                    })
                };
                let achieved = if let Some((objective_id, condition)) = semantic_objective {
                    match condition {
                        ObjectiveCondition::TargetDeath(ref target)
                        | ObjectiveCondition::TargetDeathWithoutFont(ref target) => {
                            use crate::campaign::objectives::target_death::{
                                Form, achieved_in_arena,
                            };
                            let form = if matches!(condition, ObjectiveCondition::TargetDeath(_)) {
                                Form::TargetDeath
                            } else {
                                Form::TargetDeathWithFontTypeZero
                            };
                            let target_exists = self
                                .definition
                                .semantic_level()
                                .and_then(|level| level.entity(target))
                                .is_some();
                            target_exists
                                && achieved_in_arena(form, stage, self.arena, self.targets)?
                        }
                        ObjectiveCondition::OwnedTargetAtLocation { target, location } => {
                            let RuntimeRelation::LiveEntity(slot) = stage.relation else {
                                continue;
                            };
                            let mut projected_stage = stage.clone();
                            projected_stage.axis_x = location.x.wrapping_mul(256) as i16;
                            projected_stage.axis_y = location.y.wrapping_mul(256) as i16;
                            self.definition.semantic_level().and_then(|level| level.entity(&target)).is_some()
                                && delivered(&projected_stage, slot)?
                        }
                        ObjectiveCondition::CollectedTarget(target) => {
                            let RuntimeRelation::LiveEntityIndex(slot) = stage.relation else {
                                continue;
                            };
                            self.definition.semantic_level().and_then(|level| level.entity(&target)).is_some()
                                && collected(slot)
                        }
                        ObjectiveCondition::CastleManaPercent(required_percent) => {
                            castle_mana_at_least(i32::from(required_percent))
                        }
                        ObjectiveCondition::DefeatRivalWizard(target) => {
                            // The source type-3 predicate is independent of
                            // ObjectiveText and reads the bound player's
                            // Type_str_0x2BDE byte, not the compact
                            // ActPlayerIndex bytes or linked entity life/drawing
                            // fields.
                            if stage.flags & 1 == 0 {
                                false
                            } else if let Some(target_index) = self
                                .definition
                                .rival_wizard_entity(&target)
                                .filter(|target_index| {
                                    stage.relation == RuntimeRelation::LiveEntity(*target_index)
                                })
                            {
                                self.players
                                    .iter()
                                    .find(|player| player.entity_index == target_index)
                                    .is_some_and(|player| {
                                        player.objective_player_state() == Some(0)
                                    })
                            } else {
                                false
                            }
                        }
                        ObjectiveCondition::AllOtherPlayersBanished => {
                            objective.text_selector as usize == stage_index
                                && other_players_banished
                        }
                        ObjectiveCondition::ReachLocation(location) => {
                            if objective.text_selector as usize != stage_index {
                                false
                            } else {
                                let stage_x = i32::from(i16::from_le_bytes(
                                    location.x.wrapping_mul(256).to_le_bytes(),
                                ));
                                let stage_y = i32::from(i16::from_le_bytes(
                                    location.y.wrapping_mul(256).to_le_bytes(),
                                ));
                                reached(stage_x, stage_y)
                            }
                        }
                        ObjectiveCondition::NoLivingCreatures(kind) => {
                            objective.text_selector as usize == stage_index
                            // Admit a semantic absence objective only after
                            // that creature's complete production, damage,
                            // hide, and following-pass cleanup lifecycle is
                            // shared by the authoritative arena.
                            && sim_definition::level_definition::supports_complete_creature_lifecycle(kind)
                            && self.definition
                                .creature_model(kind)
                                .and_then(|model| {
                                    present_creatures.get(usize::from(model))
                                })
                                .is_some_and(|present| !present)
                        }
                        ObjectiveCondition::NoStandingBuildings => {
                            objective.text_selector as usize == stage_index
                                && self.frame & 0x0f == 0
                                && self
                                    .definition
                                    .standing_building_chain(&objective_id)
                                    .is_some_and(|chain| {
                                        !chain.is_empty()
                                            && !building_selectors
                                                .iter()
                                                .any(|selector| chain.contains(selector))
                                    })
                        }
                    }
                } else {
                    // Legacy owner-export sessions predate the campaign
                    // definition envelope. Keep their private MC2 objective
                    // adapter until those compatibility callers are retired;
                    // descriptor sessions above always use semantic input.
                    match stage.kind {
                        1 | 2 => {
                            use crate::campaign::objectives::target_death::{
                                Form, achieved_in_arena,
                            };
                            let form = if stage.kind == 1 {
                                Form::TargetDeath
                            } else {
                                Form::TargetDeathWithFontTypeZero
                            };
                            achieved_in_arena(form, stage, self.arena, self.targets)?
                        }
                        4 => {
                            let RuntimeRelation::LiveEntity(slot) = stage.relation else {
                                continue;
                            };
                            delivered(stage, slot)?
                        }
                        6 => {
                            let RuntimeRelation::LiveEntityIndex(slot) = stage.relation else {
                                continue;
                            };
                            collected(slot)
                        }
                        0 => {
                            let RuntimeRelation::Scalar(required_percent) = stage.relation else {
                                continue;
                            };
                            let Ok(required_percent) = i32::try_from(required_percent) else {
                                continue;
                            };
                            castle_mana_at_least(required_percent)
                        }
                        3 => {
                            if stage.flags & 1 == 0 {
                                false
                            } else if let RuntimeRelation::LiveEntity(target_index) = stage.relation
                            {
                                self.players
                                    .iter()
                                    .find(|player| player.entity_index == target_index)
                                    .is_some_and(|player| {
                                        player.objective_player_state() == Some(0)
                                    })
                            } else {
                                false
                            }
                        }
                        5 => {
                            objective.text_selector as usize == stage_index
                                && reached(i32::from(stage.axis_x), i32::from(stage.axis_y))
                        }
                        8 => {
                            objective.text_selector as usize == stage_index
                                && other_players_banished
                        }
                        7 => {
                            objective.text_selector as usize == stage_index
                                && match stage.relation {
                                    RuntimeRelation::Scalar(model) if matches!(model, 2 | 4) => {
                                        usize::try_from(model)
                                            .ok()
                                            .and_then(|model| present_creatures.get(model))
                                            .is_some_and(|present| !present)
                                    }
                                    _ => false,
                                }
                        }
                        9 => false,
                        _ => false,
                    }
                };
                if let Some(threshold) = mana_threshold {
                    if achieved {
                        mana_goal_percent = 0;
                    } else if mana_goal_percent == 0
                        && stage_index == usize::from(objective.text_selector)
                        && completed.is_empty()
                    {
                        mana_goal_percent = threshold;
                    }
                }
                if achieved {
                    completed.push(stage_index);
                }
            }
            self.runtime.mana_goal_percent = mana_goal_percent;
            if completed.is_empty() {
                continue;
            }
            for &stage_index in &completed {
                self.runtime.set_objective_stage_selector_for(
                    objective_index,
                    stage_index,
                    2,
                );
                if objective_index == 0 && stage_index == LEVEL2_SELECTED_OBJECTIVE_STAGE_INDEX {
                    *self.selected_stage = 2;
                }
            }
            let next_stage = self.runtime.objectives[objective_index]
                .stage_selectors
                .iter()
                .take(stage_count)
                .position(|selector| *selector == 1);
            if crate::campaign::objectives::should_present_after_completion(
                &completed,
                objective.text_selector,
                next_stage.is_none(),
            ) {
                self.runtime.request_objective_presentation();
            }
            if let Some(next_stage) = next_stage {
                self.runtime
                    .set_objective_text_selector_for(objective_index, next_stage);
            } else {
                self.runtime
                    .set_objective_level_end_for(objective_index, 1);
            }
        }
        Ok(())
    }
}

pub(super) fn capture_economy_effect(
    arena: &SourceArena,
    players: &[PlayerSnapshot],
    event: EconomyEvent,
) -> Option<crate::campaign::journal::EconomyEffect> {
    use crate::campaign::{journal::EconomyEffect, source_arena::SourceEntityView};
    use crate::native_world::ArenaObjectKind as Kind;

    let actor = |slot, kind| {
        let handle = arena.handle(slot)?;
        matches!(arena.resolve(handle), Some(SourceEntityView::Dynamic(current)) if current == kind)
            .then_some(handle)
    };
    match event {
        // This existing dispatch is emitted after the construction child
        // is successfully allocated, including the held Castle path.
        EconomyEvent::CastleConstructionSound {
            source_entity_index,
            ..
        } => {
            let castle = actor(source_entity_index, Kind::CastleRoot)?;
            let root = arena.objects.castle_entry(source_entity_index)?;
            let owner_slot = root.owner_entity_index;
            let owner = arena.handle(owner_slot)?;
            if owner.generation != root.owner_slot_generation
                || !matches!(arena.resolve(owner), Some(SourceEntityView::Imported(row)) if row.class == 3 && matches!(row.model, 0 | 1))
                || !players.iter().any(|player| {
                    player.entity_index == owner_slot && player.active_player_index >= 0
                })
            {
                return None;
            }
            Some(EconomyEffect::CastleConstructionStarted {
                castle,
                owner_slot,
                stage: root.level,
            })
        }
        EconomyEvent::CastleDefenderCollectedSphere {
            defender_slot,
            sphere_id,
            mana,
        } => {
            // The collector has hidden the sphere, but it occupies this
            // incarnation until its own later reclaim callback.
            Some(EconomyEffect::ManaSphereCollected {
                collector: actor(defender_slot, Kind::CastleDefender)?,
                sphere: actor(u16::try_from(sphere_id).ok()?, Kind::ManaSphere)?,
                mana,
            })
        }
        EconomyEvent::CastleDefenderArrived {
            defender_slot,
            castle_id,
            mana,
        } => Some(EconomyEffect::ManaDeposited {
            collector: actor(defender_slot, Kind::CastleDefender)?,
            castle: actor(castle_id, Kind::CastleRoot)?,
            mana,
        }),
        _ => None,
    }
}

pub(super) fn validate_scenery(
    source_slot: u16,
    scenery_kind: Option<SceneryKind>,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    match (scenery_kind, handler) {
        (Some(SceneryKind::Tree), ExistingHandler::TreeLifecycle)
        | (Some(SceneryKind::Mushroom), ExistingHandler::Mushrooms)
        | (Some(SceneryKind::BallisticObject), ExistingHandler::BallisticScenery)
        | (Some(SceneryKind::Dolmen), ExistingHandler::Dolmen)
        | (Some(SceneryKind::StaticObject), ExistingHandler::StaticScenery)
        | (Some(SceneryKind::Stone), ExistingHandler::Stone | ExistingHandler::BadStone)
        | (
            Some(SceneryKind::ExitPortal | SceneryKind::SecretPortal),
            ExistingHandler::Class14Events,
        ) => Ok(()),
        (Some(kind), actual) => Err(format!(
            "scenery source slot {source_slot} is semantic {}, but the MC2 selector resolved {actual:?}",
            kind.as_str()
        )),
        (None, ExistingHandler::TreeLifecycle) => Err(format!(
            "tree source slot {source_slot} has no package-authored semantic identity"
        )),
        _ => Ok(()),
    }
}

pub(super) fn validate_item(
    source_slot: u16,
    item_kind: Option<ItemKind>,
    raw_model: u8,
    raw_action: u8,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    match (item_kind, raw_model, raw_action, handler) {
        (Some(ItemKind::PassiveItem), 0, 0, ExistingHandler::Class14Events) => Ok(()),
        (Some(ItemKind::ExperienceScroll), 5, 10, ExistingHandler::Class14Events) => Ok(()),
        (Some(kind), _, _, actual) => Err(format!(
            "item source slot {source_slot} is semantic {}, but the MC2 selector resolved model {raw_model} action {raw_action} through {actual:?}",
            kind.as_str()
        )),
        (None, 5, 10, ExistingHandler::Class14Events) => Err(format!(
            "experience-scroll source slot {source_slot} has no package-authored semantic identity"
        )),
        _ => Ok(()),
    }
}

pub(super) fn validate_switch(
    source_slot: u16,
    switch_kind: Option<SwitchKind>,
    raw_class: u8,
    raw_model: u8,
    raw_action: u8,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    match (switch_kind, raw_class, raw_model, raw_action, handler) {
        (Some(kind), 11, model, action, actual)
            if model == action
                && countdown_switch::mc2::rule_for_selector(model)
                    == Some(countdown_switch::ActivationRule::from_semantic_kind(kind))
                && matches!(
                    actual,
                    ExistingHandler::SwitchProducers
                        | ExistingHandler::ObjectiveSwitch
                        | ExistingHandler::CountdownSwitch
                ) =>
        {
            Ok(())
        }
        (Some(kind), _, _, _, actual) => Err(format!(
            "switch source slot {source_slot} is semantic {}, but the MC2 selector resolved class {raw_class} model {raw_model} action {raw_action} through {actual:?}",
            kind.as_str()
        )),
        (None, 11, 32, 32, ExistingHandler::ObjectiveSwitch) => Err(format!(
            "objective-gate source slot {source_slot} has no package-authored semantic identity"
        )),
        (None, 11, 0..=15 | 18..=44, _, _) => Err(format!(
            "switch source slot {source_slot} has package-supported model {raw_model} action {raw_action} but no semantic identity"
        )),
        _ => Ok(()),
    }
}

pub(super) fn validate_building(
    source_slot: u16,
    building_kind: Option<BuildingKind>,
    route: SourceRoute,
    raw_action: u8,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    let source_is_house = matches!(route, SourceRoute::House);
    let source_is_house_construction = matches!(
        route,
        SourceRoute::Dynamic(ArenaCursorRow {
            kind: ArenaObjectKind::AuthoredModel45,
            ..
        })
    );
    match (building_kind, handler) {
        (Some(BuildingKind::House), ExistingHandler::Class10Effects)
            if (source_is_house && matches!(raw_action, 51..=53))
                || (source_is_house_construction && raw_action == 51) =>
        {
            Ok(())
        }
        (Some(kind), actual) => Err(format!(
            "building source slot {source_slot} is semantic {}, but the MC2 selector resolved action {raw_action} through {actual:?}",
            kind.as_str()
        )),
        (None, ExistingHandler::Class10Effects)
            if source_is_house || source_is_house_construction =>
        {
            Err(format!(
                "house source slot {source_slot} has no package-authored semantic identity"
            ))
        }
        _ => Ok(()),
    }
}

/// Apply the spell consequences of the economy receipt before it is journaled.
pub(super) fn apply_castle_progression(
    live: &mut crate::native_world::Mc2LiveState,
    event: EconomyEvent,
) {
    match event {
        EconomyEvent::CastleStageDestroyed {
            source_entity_index,
            next_level,
            ..
        } if next_level != 0 => {
            if let Some(castle) = live.arena.castle_entry(source_entity_index) {
                live.refresh_castle_spell_profile(
                    castle.owner_entity_index, true, Some(i32::from(next_level)),
                );
            }
        }
        EconomyEvent::CastleConstructionSound { source_entity_index, .. } => {
            // sub60480 issues this receipt only after model42 NewEvent succeeds,
            // including a successful child with a partially allocated controller.
            if let Some(owner) = live.arena.castle_at(source_entity_index)
                .map(|castle| castle.source_id_entity_index)
            {
                live.set_player_castle_destroyed(owner, 0);
                live.refresh_castle_spell_profile(owner, true, None);
                super::award_source_spell_experience(
                    live, owner, crate::native_world::CASTLE_SPELL_FAMILY, 1,
                );
            }
        }
        _ => {}
    }
}
