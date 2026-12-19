//! Live ordered target views for Fireball guidance and projectile collision.

use crate::native_world::*;

/// One live source-list row eligible for Fireball target acquisition. The
/// caller supplies rows in remc2 list order: class 3 first, then class-5
/// model buckets 0..28 excluding model 22.
#[cfg(feature = "mc2")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireballGuidanceTarget {
    pub source_slot: u16,
    pub source_id: u16,
    pub class: u8,
    pub model: u8,
    pub stage_mode: u8,
    pub parent_entity_index: u16,
    pub top_position: Position,
}

#[cfg(feature = "mc2")]
impl FireballGuidanceTarget {
    /// sub_67CB0 preserves birth identity when Alliance changes allegiance.
    pub(crate) fn can_be_acquired_by(self, owner: u16) -> bool {
        self.source_id != owner
            && (self.class != 5 || self.stage_mode != 14 || self.parent_entity_index != owner)
    }
}

/// One map-linked collision row read by `sub_10780` after flyer movement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FireballCollisionTarget {
    pub source_slot: u16,
    pub source_id: u16,
    pub class: u8,
    pub model: u8,
    pub position: Position,
    pub half_width: i16,
    pub vertical_offset: i16,
    pub half_height: i16,
}

#[cfg(feature = "mc2")]
impl WorldObjectState {
    /// Rebuild the source target-list view consumed by `sub_67CB0`: live
    /// class-3 rows first, followed by class-5 model buckets in numeric model
    /// order.  The imported rows retain their package link order; typed Bee
    /// rows join their model-2 bucket by fixed source slot.
    pub(crate) fn fireball_guidance_targets(
        &self,
        imported_entities: &[EntitySnapshot],
    ) -> std::result::Result<Vec<FireballGuidanceTarget>, String> {
        let class3_slots = imported_entities
            .iter()
            .filter(|entity| {
                entity.index != 0
                    && entity.active
                    && entity.life >= 0
                    && entity.class == 3
                    && entity.control_flags & 0x20 == 0
                    && entity.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            })
            .map(|entity| entity.index)
            .collect::<BTreeSet<_>>();
        let linked = class3_slots
            .iter()
            .filter_map(|slot| imported_entities.get(usize::from(*slot))?.next_relation)
            .collect::<BTreeSet<_>>();
        let mut targets = Vec::new();
        if let Some(mut current) = class3_slots
            .iter()
            .copied()
            .find(|slot| !linked.contains(slot))
        {
            let mut visited = BTreeSet::new();
            while current != 0 && visited.insert(current) {
                let Some(entity) = imported_entities.get(usize::from(current)) else {
                    break;
                };
                if class3_slots.contains(&current) {
                    let collision = entity.collision_target();
                    targets.push(FireballGuidanceTarget {
                        source_slot: current,
                        source_id: entity.source_id,
                        class: entity.class,
                        model: entity.model,
                        stage_mode: entity.record[77],
                        parent_entity_index: entity.source_spell_parent_entity_index(),
                        top_position: Position {
                            z: entity
                                .position
                                .z
                                .wrapping_add(collision.collision_vertical_offset),
                            ..entity.position
                        },
                    });
                }
                current = entity.next_relation.unwrap_or(0);
            }
        }

        for model in 0..=28 {
            if model == 22 {
                continue;
            }
            let mut bucket = imported_entities
                .iter()
                .filter(|entity| {
                    entity.index != 0
                        && entity.active
                        && entity.life >= 0
                        && entity.class == 5
                        && entity.model == model
                        && !matches!(entity.action, 180 | 232 | 234)
                        && entity.record_bytes().get(61).copied().unwrap_or_default() != 0
                        && entity.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
                })
                .map(|entity| {
                    let collision = entity.collision_target();
                    FireballGuidanceTarget {
                        source_slot: entity.index,
                        source_id: entity.source_id,
                        class: entity.class,
                        model: entity.model,
                        stage_mode: entity.record[77],
                        parent_entity_index: entity.source_spell_parent_entity_index(),
                        top_position: Position {
                            z: entity
                                .position
                                .z
                                .wrapping_add(collision.collision_vertical_offset),
                            ..entity.position
                        },
                    }
                })
                .collect::<Vec<_>>();
            if model == 2 {
                bucket.extend(self.bee_creatures.iter().filter_map(|bee| {
                    (bee.active && bee.drawing_enabled && bee.life >= 0 && bee.source_byte_39 != 0)
                        .then_some(FireballGuidanceTarget {
                            source_slot: bee.source_entity_index,
                            source_id: bee.entity_id,
                            class: 5,
                            model: 2,
                            stage_mode: bee.stage_var2,
                            parent_entity_index: bee.parent_entity_index,
                            top_position: bee.position,
                        })
                }));
            }
            if matches!(
                model,
                creatures::archer::ARCHER_MODEL | creatures::firefly::FIREFLY_MODEL
            ) {
                for source in self.authored_class5.iter().filter(|source| {
                    source.active
                        && source.drawing_enabled
                        && source.life >= 0
                        && source.model == model
                        && !matches!(source.action, 180 | 232 | 234)
                        && source.source_byte_39 != 0
                }) {
                    let (source_id, stage_mode, parent_entity_index) = if model
                        == creatures::archer::ARCHER_MODEL
                    {
                        let state = self
                            .authored_class5_archer
                            .iter()
                            .find(|state| state.source_entity_index == source.source_entity_index)
                            .ok_or_else(|| {
                                format!(
                                    "Fireball target {} lost its Archer state",
                                    source.source_entity_index,
                                )
                            })?;
                        (state.entity_id, state.stage.mode, state.stage.parent)
                    } else {
                        let state = self
                            .authored_fireflies
                            .iter()
                            .find(|state| state.source_entity_index == source.source_entity_index)
                            .ok_or_else(|| {
                                format!(
                                    "Fireball target {} lost its Firefly state",
                                    source.source_entity_index,
                                )
                            })?;
                        (state.entity_id, state.stage_var2, state.parent_entity_index)
                    };
                    bucket.push(FireballGuidanceTarget {
                        source_slot: source.source_entity_index,
                        source_id,
                        class: 5,
                        model: source.model,
                        stage_mode,
                        parent_entity_index,
                        top_position: source.position,
                    });
                }
            }
            if model == creatures::dragon::DRAGON_MODEL {
                bucket.extend(self.authored_class5.iter().filter_map(|source| {
                    let render = self
                        .authored_dragons
                        .iter()
                        .find(|render| render.source_entity_index == source.source_entity_index)?;
                    (source.active
                        && source.drawing_enabled
                        && source.life >= 0
                        && source.model == model
                        && !matches!(source.action, 180 | 232 | 234)
                        && source.source_byte_39 != 0)
                        .then_some(FireballGuidanceTarget {
                            source_slot: source.source_entity_index,
                            source_id: render.entity_id,
                            class: 5,
                            model: source.model,
                            stage_mode: render.stage_var2,
                            parent_entity_index: render.parent_entity_index,
                            top_position: Position {
                                z: source.position.z.wrapping_add(render.render_yaw),
                                ..source.position
                            },
                        })
                }));
            }
            bucket.sort_unstable_by_key(|target| target.source_slot);
            targets.extend(bucket);
        }
        Ok(targets)
    }

    /// Project the map-linked rows needed by `sub_10780`. The qualified
    /// Level-2 route exercises imported class-3 rows, typed Bee rows, and the
    /// typed Castle root; all retain the source low-byte collision flag and
    /// fixed slot identity used by the map chain.
    pub(crate) fn fireball_collision_targets(
        &self,
        imported_entities: &[EntitySnapshot],
    ) -> Vec<FireballCollisionTarget> {
        self.projectile_collision_targets(imported_entities, false)
    }

    /// sub_10780 follows current linked addresses even while hidden or dead;
    /// the arrow callback applies the source bit8 and selector predicates.
    pub(crate) fn arrow_collision_targets(
        &self,
        imported_entities: &[EntitySnapshot],
    ) -> Vec<FireballCollisionTarget> {
        self.projectile_collision_targets(imported_entities, true)
    }

    pub(crate) fn projectile_collision_targets(
        &self,
        imported_entities: &[EntitySnapshot],
        retain_linked: bool,
    ) -> Vec<FireballCollisionTarget> {
        let mut targets = imported_entities
            .iter()
            .filter(|entity| {
                entity.index != 0
                    && entity.active
                    && (retain_linked
                        || entity.life >= 0 && entity.control_flags & ENTITY_DRAW_DISABLED_BIT == 0)
                    && (!retain_linked || self.live_arena_kind(entity.index).is_none())
                    && entity.control_flags & 8 != 0
                    && self.map_chains.is_linked(entity.index)
            })
            .map(|entity| {
                let collision = entity.collision_target();
                FireballCollisionTarget {
                    source_slot: entity.index,
                    source_id: entity.source_id,
                    class: entity.class,
                    model: entity.model,
                    position: entity.position,
                    half_width: collision.collision_half_width,
                    vertical_offset: collision.collision_vertical_offset,
                    half_height: collision.collision_half_height,
                }
            })
            .collect::<Vec<_>>();
        targets.extend(self.bee_creatures.iter().filter_map(|bee| {
            (bee.active
                && (retain_linked || bee.drawing_enabled && bee.life >= 0)
                && bee.control_flags & 8 != 0
                && self.map_chains.is_linked(bee.source_entity_index))
            .then_some(FireballCollisionTarget {
                source_slot: bee.source_entity_index,
                source_id: bee.entity_id,
                class: 5,
                model: 2,
                position: bee.position,
                half_width: bee.shift_rot_x as i16,
                vertical_offset: bee.collision_vertical_offset,
                half_height: bee.shift_rot_y as i16,
            })
        }));
        targets.extend(self.castle_defenders.iter().filter_map(|actor| {
            (actor.active
                && (retain_linked || actor.drawing_enabled() && actor.life >= 0)
                && actor.control_flags & 8 != 0
                && self.map_chains.is_linked(actor.source_entity_index))
            .then_some(FireballCollisionTarget {
                source_slot: actor.source_entity_index,
                source_id: actor.id_entity_index,
                class: 5,
                model: 15,
                position: actor.position,
                half_width: actor.shift_rot_x,
                vertical_offset: actor.collision_vertical_offset,
                half_height: actor.fov,
            })
        }));
        targets.extend(self.authored_class5.iter().filter_map(|source| {
            (source.active
                && (retain_linked || source.drawing_enabled && source.life >= 0)
                && matches!(
                    source.model,
                    crate::goat::GOAT_MODEL
                        | creatures::archer::ARCHER_MODEL
                        | creatures::firefly::FIREFLY_MODEL
                )
                && self.map_chains.is_linked(source.source_entity_index))
            .then_some(FireballCollisionTarget {
                source_slot: source.source_entity_index,
                source_id: if source.model == creatures::archer::ARCHER_MODEL {
                    self.authored_class5_archer
                        .iter()
                        .find(|actor| actor.source_entity_index == source.source_entity_index)
                        .map_or(source.source_entity_index, |actor| actor.entity_id)
                } else {
                    source.source_entity_index
                },
                class: 5,
                model: source.model,
                position: source.position,
                half_width: source.shift_rot_x,
                vertical_offset: if source.model == creatures::archer::ARCHER_MODEL {
                    creatures::archer::collision_vertical_offset(source.particle_index)
                } else if source.model == crate::goat::GOAT_MODEL {
                    crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT
                } else {
                    0
                },
                half_height: source.shift_rot_y,
            })
        }));
        targets.extend(self.authored_class5.iter().filter_map(|source| {
            let render = self
                .authored_dragons
                .iter()
                .find(|render| render.source_entity_index == source.source_entity_index)?;
            (source.active
                && (retain_linked
                    || source.drawing_enabled
                        && source.life >= 0
                        && render.control_flags & ENTITY_DRAW_DISABLED_BIT == 0)
                && source.model == creatures::dragon::DRAGON_MODEL
                && render.control_flags & 8 != 0
                && self.map_chains.is_linked(source.source_entity_index))
            .then_some(FireballCollisionTarget {
                source_slot: source.source_entity_index,
                source_id: source.source_entity_index,
                class: 5,
                model: source.model,
                position: source.position,
                half_width: render.render_pitch,
                vertical_offset: render.render_yaw,
                half_height: render.render_fov,
            })
        }));
        targets.extend(self.authored_dragon_parts.iter().filter_map(|part| {
            (part.active
                && (retain_linked || part.drawing_enabled && part.life >= 0)
                && self.map_chains.is_linked(part.source_entity_index))
            .then_some(FireballCollisionTarget {
                source_slot: part.source_entity_index,
                source_id: part.entity_id,
                class: 5,
                model: part.model,
                position: part.position,
                half_width: part.render_pitch,
                vertical_offset: part.render_yaw,
                half_height: part.render_fov,
            })
        }));
        for castle in self.live_castles().filter(|castle| {
            (retain_linked
                || castle.life >= 0 && castle.control_flags & ENTITY_DRAW_DISABLED_BIT == 0)
                && castle.control_flags & 8 != 0
                && self.map_chains.is_linked(castle.source_entity_index)
        }) {
            targets.push(FireballCollisionTarget {
                source_slot: castle.source_entity_index,
                source_id: castle.source_id_entity_index,
                class: castle.source_class,
                model: castle.source_model,
                position: castle.position,
                half_width: castle.shift_pitch,
                vertical_offset: castle.shift_yaw,
                half_height: castle.shift_fov,
            });
        }
        if retain_linked {
            targets.extend(self.authored_class5.iter().filter_map(|source| {
                let state = self
                    .authored_class5_model3
                    .iter()
                    .find(|state| state.source_entity_index == source.source_entity_index)?;
                (source.active
                    && source.model == 3
                    && state.control_flags & 8 != 0
                    && self.map_chains.is_linked(source.source_entity_index))
                .then_some(FireballCollisionTarget {
                    source_slot: source.source_entity_index,
                    source_id: state.entity_id,
                    class: 5,
                    model: 3,
                    position: source.position,
                    half_width: state.render_pitch,
                    vertical_offset: state.render_yaw,
                    half_height: state.render_fov,
                })
            }));
            targets.extend(
                self.authored_class5_model3_children
                    .iter()
                    .filter_map(|part| {
                        (part.active
                            && part.control_flags & 8 != 0
                            && self.map_chains.is_linked(part.source_entity_index))
                        .then_some(FireballCollisionTarget {
                            source_slot: part.source_entity_index,
                            source_id: part.parent_entity_index,
                            class: 5,
                            model: part.model,
                            position: part.position,
                            half_width: part.render_pitch,
                            vertical_offset: part.render_yaw,
                            half_height: part.render_fov,
                        })
                    }),
            );
        }
        targets
    }
}
