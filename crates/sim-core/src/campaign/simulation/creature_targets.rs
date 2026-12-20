use super::creature_dispatch;
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    AuthoredFeature, BeeCreatureRuntime, ENTITY_DRAW_DISABLED_BIT, EntitySnapshot,
    GoatPlayerTarget, ImportedCreature, SettlementState,
    MODEL3_RAW_SOURCE_DISABLED_BIT, MODEL3_TARGET_HALF_ANGLE, MODEL3_TARGET_RANGE, Mc2Simulation,
    MissionContentSession, RivalWizardRoster, source_target,
};
use crate::{Position, angle_distance, heading_for_positions};
use std::collections::BTreeSet;

impl Mc2Simulation {
    pub(in crate::native_world) fn bee_class3_targets(&self) -> Vec<(u16, Position, u32)> {
        let live = &self.session.state.live;
        if self.core.active_coop().is_some() {
            return self.human_targets().map(|(_, entity, position)| {
                (entity, position, live.arena.entities[usize::from(entity)].control_flags)
            }).collect();
        }
        let mut targets = creature_dispatch::class_three_targets(
            live.arena.entities(),
            live.core.state.entity_index,
            live.core.state.position,
            None,
            |index, position, flags| (index, position, flags),
        );
        // The fixed arena supplies the same position, life and orientation to
        // single-target readers. Include slot-bound bodies that are outside
        // the imported class chain in the multiplayer candidate list.
        if live.lockstep_tick.is_some() {
            for (_, entity, position) in self.human_targets() {
                if !targets.iter().any(|(id, _, _)| *id == entity) {
                    let actor = &live.arena.entities[usize::from(entity)];
                    targets.push((entity, position, actor.control_flags));
                }
            }
        }
        targets
    }

    pub(in crate::native_world) fn model3_class3_target(
        &self,
        source: &ImportedCreature,
    ) -> Option<EntitySnapshot> {
        let radius_squared = MODEL3_TARGET_RANGE * MODEL3_TARGET_RANGE;
        let mut nearest: Option<(u32, EntitySnapshot)> = None;
        for (entity_index, position, control_flags) in self.bee_class3_targets() {
            let Some(entity) = self
                .session
                .state
                .live
                .arena
                .entities
                .get(usize::from(entity_index))
            else {
                continue;
            };
            let dx = i32::from(position.x.wrapping_sub(source.position.x).cast_signed());
            let dy = i32::from(position.y.wrapping_sub(source.position.y).cast_signed());
            let distance = dx
                .wrapping_mul(dx)
                .wrapping_add(dy.wrapping_mul(dy))
                .cast_unsigned();
            if distance > radius_squared
                || control_flags & MODEL3_RAW_SOURCE_DISABLED_BIT != 0
                || angle_distance(
                    i32::from(source.yaw),
                    heading_for_positions(source.position, position),
                ) >= MODEL3_TARGET_HALF_ANGLE
            {
                continue;
            }
            if nearest
                .as_ref()
                .is_some_and(|(nearest_distance, _)| distance >= *nearest_distance)
            {
                continue;
            }
            let mut target = entity.clone();
            target.position = position;
            target.control_flags = control_flags;
            nearest = Some((distance, target));
        }
        nearest.map(|(_, target)| target)
    }

    /// Resolve the source `word_0x96` relation used by Bee action 18. The
    /// source falls back to action 17 for a missing, dead, or draw-disabled
    /// target, but retains the stale relation so the next action-17 scan may
    /// overwrite it. The second tuple field is the target's
    /// `array_0x52_82.yaw` height offset, not its orientation yaw; the third
    /// field preserves validity so action 18 can apply the source Z step
    /// before taking its invalid-target fallback.
    pub(in crate::native_world) fn bee_entity_target(
        &self,
        target_index: u16,
    ) -> Option<(Position, i16, bool)> {
        let live = &self.session.state.live;
        bee_entity_target(&live.arena, &live.core, target_index)
    }

    pub(in crate::native_world) fn bee_action18_target(
        &self,
        source: &BeeCreatureRuntime,
    ) -> Option<(Position, i16, bool)> {
        source
            .target_entity_index
            .and_then(|target_index| self.bee_entity_target(target_index))
    }

    pub(in crate::native_world) fn archer_target(
        &self,
        entity_index: u16,
    ) -> Option<crate::native_world::creatures::archer::mc2::ArcherTarget> {
        let live = &self.session.state.live;
        archer_target(&live.arena, &live.rival_wizards, entity_index)
    }

    pub(super) fn bind_archer_authored_route(
        &mut self,
        feature: AuthoredFeature,
        source_slot: u16,
    ) {
        let live = &mut self.session.state.live;
        archer_authored_route(
            &mut live.arena,
            &mut live.core,
            &mut live.mission,
            feature,
            source_slot,
        )
    }

    pub(super) fn bind_trader_authored_route(
        &mut self,
        feature: AuthoredFeature,
        source_slot: u16,
    ) {
        let live = &mut self.session.state.live;
        trader_authored_route(
            &mut live.arena,
            &mut live.core,
            &mut live.mission,
            feature,
            source_slot,
        )
    }

    /// Project the source class-5 model list consumed by `sub_1C310`'s
    /// peer-steering pass. `UpdateEntities_57730` excludes dead rows and the
    /// action 180/232/234 no-call states, retains source-arena order, and
    /// appends dynamically allocated authored Bees in allocation order. The
    /// source compares `id_0x1A_26`, not the pool slot.
    pub(in crate::native_world) fn bee_peer_rows(&self, model: u8) -> Vec<(u16, Position)> {
        let live = &self.session.state.live;
        bee_peer_rows(&live.arena, model)
    }

    pub(in crate::native_world) fn trader_target(
        &self,
        slot: u16,
    ) -> Option<crate::native_world::creatures::settlements::trader::TraderTarget> {
        let live = &self.session.state.live;
        crate::native_world::creatures::settlements::trader::target_in_arena(&live.arena, &live.ordinary.houses, slot)
    }

    pub(in crate::native_world) fn apply_trader_target(
        &mut self,
        target: crate::native_world::creatures::settlements::trader::TraderTarget,
    ) {
        let live = &mut self.session.state.live;
        crate::native_world::creatures::settlements::trader::apply_target_in_arena(
            &mut live.arena,
            &mut live.ordinary.houses,
            target,
        );
    }

    pub(in crate::native_world) fn trader_linked_rows(
        &self,
        linked_head: u16,
    ) -> Vec<crate::native_world::creatures::settlements::trader::TraderLinkedState> {
        let live = &self.session.state.live;
        trader_linked_rows(&live.arena, linked_head)
    }

    pub(in crate::native_world) fn trader_building_candidates(
        &self,
        frozen: Option<&[u16]>,
    ) -> Vec<crate::native_world::creatures::settlements::trader::TraderBuildingCandidate> {
        let live = &self.session.state.live;
        trader_building_candidates(&live.arena, &live.ordinary, frozen)
    }

    pub(in crate::native_world) fn goat_player_targets(&self) -> Vec<GoatPlayerTarget> {
        let live = &self.session.state.live;
        if live.lockstep_tick.is_some() {
            return self.bee_class3_targets().into_iter()
                .filter(|&(id, _, _)| live.arena.entities[usize::from(id)].model == 0)
                .map(|(entity_index, position, control_flags)| GoatPlayerTarget {
                    entity_index, position, control_flags,
                })
                .collect();
        }
        creature_dispatch::class_three_targets(
            live.arena.entities(),
            live.core.state.entity_index,
            live.core.state.position,
            Some(0),
            |entity_index, position, control_flags| GoatPlayerTarget {
                entity_index,
                position,
                control_flags,
            },
        )
    }

    pub(super) fn firefly_attack_target(
        &self,
        entity_index: u16,
    ) -> std::result::Result<Option<crate::native_world::creatures::firefly::FireflyAttackTarget>, String> {
        let live = &self.session.state.live;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            player: Some((
                live.core.state.entity_index,
                live.core.state.position,
                live.player_life,
            )),
            player_orientation: Some((live.core.state.yaw, live.core.state.roll_accumulator)),
            collision_shapes: self.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let Some(entity) = source_target::read(&live.arena, context, entity_index)? else {
            return Ok(None);
        };
        if !entity.active || entity.life < 0 || entity.drawing_disabled() {
            return Ok(None);
        }
        let yaw = entity
            .yaw
            .ok_or_else(|| format!("Firefly target {entity_index} has no current yaw"))?;
        Ok(Some(crate::native_world::creatures::firefly::FireflyAttackTarget {
            entity_index,
            class: entity.class,
            model: entity.model,
            position: entity.position,
            yaw,
            live: true,
        }))
    }

    pub(super) fn current_dragon_projectile_threats(
        &self,
    ) -> Vec<crate::native_world::creatures::dragon::DragonProjectileThreat> {
        let live = &self.session.state.live;
        current_dragon_projectile_threats(&live.arena)
    }
}

fn bee_entity_target(
    arena: &SourceArena,
    core: &CanonicalRuntimeState,
    target_index: u16,
) -> Option<(Position, i16, bool)> {
    let target = arena
        .entities
        .iter()
        .find(|entity| entity.index == target_index)?;
    let valid =
        target.active && target.life >= 0 && target.control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
    if target.index == core.state.entity_index {
        let local = arena
            .entities
            .get(usize::from(core.state.entity_index))
            .expect("local player entity row");
        Some((core.state.position, local.array_yaw(), valid))
    } else {
        Some((target.position, target.array_yaw(), valid))
    }
}

fn archer_target(
    arena: &SourceArena,
    rivals: &RivalWizardRoster,
    entity_index: u16,
) -> Option<crate::native_world::creatures::archer::mc2::ArcherTarget> {
    let mut target = crate::native_world::creatures::archer::mc2::target_in_arena(arena, entity_index)?;
    target.word_0x248 = crate::native_world::creatures::archer::mc2::player_target_ticks(arena, entity_index);
    if let Some(ai) = rivals.get_in_arena(arena, entity_index) {
        let state = ai.common_upkeep(0);
        if state.source_slot == entity_index {
            target.word_0x248 = state.word_0x248 as u16;
        }
    }
    Some(target)
}

fn archer_authored_route(
    arena: &mut SourceArena,
    core: &mut CanonicalRuntimeState,
    mission: &mut MissionContentSession,
    feature: AuthoredFeature,
    source_slot: u16,
) {
    let stage = mission
        .authored_stage_variable_for(feature, core.runtime.active_stage_variable_count());
    if let Some(stage) = stage {
        crate::native_world::creatures::archer::mc2::bind_authored_archer_route(
            &mut *arena,
            &mut core.runtime,
            source_slot,
            stage.index,
        );
    }
}

fn trader_authored_route(
    arena: &mut SourceArena,
    core: &mut CanonicalRuntimeState,
    mission: &mut MissionContentSession,
    feature: AuthoredFeature,
    source_slot: u16,
) {
    let index = mission
        .authored_stage_variable_for(feature, core.runtime.active_stage_variable_count())
        .map_or(0, |stage| stage.index);

    crate::native_world::creatures::settlements::trader::bind_authored_route(&mut *arena, &mut core.runtime, source_slot, index);
}

fn bee_peer_rows(arena: &SourceArena, model: u8) -> Vec<(u16, Position)> {
    let mut peers = arena
        .entities
        .iter()
        .filter(|entity| {
            entity.active
                && entity.life >= 0
                && entity.class == 5
                && entity.model == model
                && !matches!(entity.action, 0xB4 | 0xE8 | 0xEA)
        })
        .map(|entity| (entity.source_id, entity.position))
        .collect::<Vec<_>>();
    peers.extend(
        arena
            .bee_creatures()
            .iter()
            .filter(|source| source.active && source.life >= 0 && source.model == model)
            .map(|source| (source.entity_id, source.position)),
    );
    peers
}

fn trader_linked_rows(
    arena: &SourceArena,
    linked_head: u16,
) -> Vec<crate::native_world::creatures::settlements::trader::TraderLinkedState> {
    let mut current = linked_head;
    let mut visited = BTreeSet::new();
    let mut linked = Vec::new();
    while current != 0 && visited.insert(current) {
        let Some(entity) = arena.entities.get(usize::from(current)) else {
            break;
        };
        linked.push(crate::native_world::creatures::settlements::trader::TraderLinkedState {
            entity_index: entity.index,
            next_entity_index: entity.word_34(),
            life: entity.life,
            current_attacker: entity.word_26(),
            model: entity.model,
        });
        current = entity.word_34();
    }
    linked
}

fn trader_building_candidates(
    arena: &SourceArena,
    ordinary: &SettlementState,
    frozen: Option<&[u16]>,
) -> Vec<crate::native_world::creatures::settlements::trader::TraderBuildingCandidate> {
    let views = arena.settlement_source_views(
        &ordinary.houses,
        ordinary.villagers.villagers(),
        &ordinary.house_parameters,
    );
    views
        .into_iter()
        .filter(|row| {
            row.active
                && (row.class, row.model) == (10, 45)
                && frozen.is_none_or(|slots| slots.contains(&row.source_entity_index))
        })
        .map(|row| crate::native_world::creatures::settlements::trader::TraderBuildingCandidate {
            entity_index: row.source_entity_index,
            position: row.position,
            eligible: row.villager_entry_eligible,
        })
        .collect()
}

fn current_dragon_projectile_threats(
    arena: &SourceArena,
) -> Vec<crate::native_world::creatures::dragon::DragonProjectileThreat> {
    use crate::native_world::creatures::dragon::DragonProjectileThreat;

    let dynamic_slots = arena
        .live_arena_slots()
        .into_iter()
        .map(|(slot, _)| slot)
        .collect::<BTreeSet<_>>();
    let mut rows = arena
        .entities
        .iter()
        .filter(|row| row.active && row.class == 9 && !dynamic_slots.contains(&row.index))
        .map(|row| DragonProjectileThreat {
            source_slot: row.index,
            target: row.source_word_96(),
            life: row.life,
            flags: row.control_flags,
            yaw: row.yaw,
        })
        .collect::<Vec<_>>();
    rows.extend(
        arena
            .fireball_projectiles()
            .iter()
            .filter(|row| row.active)
            .map(|row| DragonProjectileThreat {
                source_slot: row.source_entity_index,
                target: row.target_source_entity_index,
                life: i32::from(row.life),
                yaw: row.yaw,
                flags: row.control_flags
                    | if row.drawing_disabled {
                        ENTITY_DRAW_DISABLED_BIT
                    } else {
                        0
                    },
            }),
    );
    rows.extend(
        arena
            .possession_projectiles()
            .iter()
            .filter(|row| row.active)
            .map(|row| DragonProjectileThreat {
                source_slot: row.source_entity_index,
                target: row.target_source_entity_index,
                life: i32::from(row.life),
                yaw: row.yaw,
                flags: 0,
            }),
    );
    rows.extend(
        arena
            .castle_projectiles()
            .iter()
            .filter(|row| row.active)
            .map(|row| DragonProjectileThreat {
                source_slot: row.source_entity_index,
                target: row.source_word_96,
                life: row.life,
                yaw: row.yaw,
                flags: row.control_flags
                    | if row.drawing_disabled {
                        ENTITY_DRAW_DISABLED_BIT
                    } else {
                        0
                    },
            }),
    );
    rows.extend(
        arena
            .authored_class5_archer_children()
            .iter()
            .filter(|row| row.active && row.source_class == 9)
            .map(|row| DragonProjectileThreat {
                source_slot: row.source_entity_index,
                target: row.word_0x96,
                life: i32::from(row.life),
                yaw: row.yaw,
                flags: row.control_flags
                    | if row.drawing_enabled {
                        0
                    } else {
                        ENTITY_DRAW_DISABLED_BIT
                    },
            }),
    );
    rows.extend(
        arena
            .model6_spawned_children()
            .iter()
            .filter(|row| row.active && row.source_class == 9)
            .map(|row| DragonProjectileThreat {
                source_slot: row.source_entity_index,
                target: 0,
                life: i32::from(row.life),
                yaw: row.yaw,
                flags: row.control_flags,
            }),
    );
    rows
}
