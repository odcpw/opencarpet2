use crate::FlightWorld;
use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;
use crate::native_world::{Mc2DispatchEvent, Mc2Simulation, creatures};

impl Mc2Simulation {
    /// Consume the authored class-5/model-3/9 rows behind the live
    /// class-10/model-45 row 153.  The pinned group scan reaches all seven
    /// rows in source order; allocation is transactional so a source-pool
    /// failure cannot expose a partial group.
    pub(in crate::native_world) fn activate_authored_class5_group(
        &mut self,
        pass: u8,
        producer_slot: u16,
        target_group: u16,
    ) {
        if target_group != 22 {
            return;
        }
        let rows = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .filter(|feature| {
                feature.activation_group == 22
                    && feature.kind == 5
                    && matches!(feature.subtype, 3 | 9)
                    && !self
                        .session
                        .state
                        .live
                        .activation
                        .class5
                        .contains(&feature.index)
            })
            .collect::<Vec<_>>();
        if rows.is_empty() {
            return;
        }
        let economy_before = self.session.state.live.arena.clone();
        let activated_before = self.session.state.live.activation.class5.clone();
        let mut activated = Vec::with_capacity(rows.len());
        for feature in rows {
            let terrain = &self.session.state.live.terrain;
            let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
            let source = if feature.subtype == 3 {
                self.session
                    .definition
                    .authored_creature_max_life(feature.index)
                    .map(u32::cast_signed)
                    .and_then(|max_life| {
                        let live = &mut self.session.state.live;
                        creatures::worm::dynamic::construct_authored_with_body_policy(
                            &mut live.arena,
                            &mut live.terrain,
                            feature.index,
                            position,
                            max_life,
                            &self.session.definition.presentation.particles,
                            self.session.replay_policy.legacy_worm_body_health,
                        )
                    })
            } else if feature.subtype == 9 {
                let max_life = self
                    .session
                    .definition
                    .authored_creature_max_life(feature.index)
                    .map(u32::cast_signed)
                    .unwrap_or(crate::level_definition::SKELETON_CLASS_PROPERTIES.max_life);
                self.session.state.live.arena.allocate_authored_skeleton(
                    feature.index,
                    position,
                    max_life,
                    terrain,
                )
            } else if feature.subtype == 14 {
                self.session
                    .definition
                    .authored_creature_max_life(feature.index)
                    .map(u32::cast_signed)
                    .and_then(|max_life| {
                        self.session.state.live.arena.allocate_authored_trader(
                            feature.index,
                            position,
                            max_life,
                            terrain,
                        )
                    })
            } else {
                self.session.state.live.arena.allocate_authored_class5(
                    feature.index,
                    u8::try_from(feature.subtype).unwrap_or(u8::MAX),
                    position,
                    terrain,
                )
            };
            let Some(source) = source else {
                self.session.state.live.arena = economy_before;
                self.session.state.live.activation.class5 = activated_before;
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot: producer_slot,
                    message: format!(
                        "Level 2 authored class5 group {target_group} row {} could not allocate",
                        feature.index
                    ),
                });
                return;
            };
            if source.model == 9 {
                let live = &mut self.session.state.live;
                if let Err(message) = live.arena.promote_authored_skeleton(
                    source.source_entity_index,
                    &self.session.definition.presentation.particles,
                    &self.session.definition.presentation.entity_parameters
                        [usize::from(MC2_SKELETON_ASSETS.descriptor)],
                ) {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot: producer_slot,
                        message,
                    });
                    return;
                }
                if let Some(stage) = live.mission.authored_stage_variable_for(
                    feature,
                    live.core.runtime.active_stage_variable_count(),
                ) {
                    live.arena.entities[usize::from(source.source_entity_index)].record[78..80]
                        .copy_from_slice(&u16::from(stage.index).to_le_bytes());
                }
            }
            self.session
                .state
                .live
                .activation
                .class5
                .insert(feature.index);
            activated.push((feature.index, source.source_entity_index));
        }
        self.push_dispatch_effect(Mc2DispatchEvent::AuthoredGroupActivated {
            pass,
            source_slot: producer_slot,
            group: target_group,
            authored_indices: activated
                .into_iter()
                .map(|(index, _)| index)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        });
    }

    pub(in crate::native_world) fn activate_authored_spell_group(
        &mut self,
        pass: u8,
        producer_slot: u16,
        target_group: u16,
    ) {
        if target_group == 22 {
            self.activate_authored_class5_group(pass, producer_slot, target_group);
        }
        let rows = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .filter(|feature| {
                feature.activation_group == i16::try_from(target_group).unwrap_or(-1)
                    && feature.kind == 15
                    && matches!(feature.subtype, 6 | 11)
            })
            .collect::<Vec<_>>();
        if rows.len() != 1 {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot: producer_slot,
                message: format!(
                    "Level 2 producer group {target_group} has {} rows, expected 1",
                    rows.len()
                ),
            });
            return;
        }
        let feature = rows[0];
        if !matches!((feature.kind, feature.subtype), (15, 6 | 11)) {
            self.push_dispatch_effect(Mc2DispatchEvent::Error {
                pass,
                source_slot: producer_slot,
                message: format!(
                    "Level 2 producer group {target_group} row {} is not a spell source",
                    feature.index
                ),
            });
            return;
        }
        let economy_before = self.session.state.live.arena.clone();
        let shared_before = self.session.state.live.shared_spells.clone();
        let source_slot = match self
            .session
            .state
            .live
            .materialize_group_spell(feature, &self.session.definition.presentation.particles)
        {
            Ok(Some(source_slot)) => source_slot,
            Ok(None) => {
                self.session.state.live.arena = economy_before;
                self.session.state.live.shared_spells = shared_before;
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot: producer_slot,
                    message: format!(
                        "Level 2 producer group {target_group} row {} could not allocate",
                        feature.index
                    ),
                });
                return;
            }
            Err(error) => {
                self.session.state.live.arena = economy_before;
                self.session.state.live.shared_spells = shared_before;
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot: producer_slot,
                    message: error.to_string(),
                });
                return;
            }
        };
        let companion = if target_group == 27 {
            self.session
                .state
                .live
                .mission
                .authored_features()
                .iter()
                .copied()
                .find(|candidate| {
                    candidate.activation_group == 27
                        && candidate.kind == 10
                        && candidate.subtype == 17
                        && !self
                            .session
                            .state
                            .live
                            .activation
                            .model17
                            .contains(&candidate.index)
                })
        } else {
            None
        };
        if let Some(companion) = companion {
            if self.allocate_grouped_meteor(companion).is_none() {
                self.session.state.live.arena = economy_before;
                self.session.state.live.shared_spells = shared_before;
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot: producer_slot,
                    message: format!(
                        "Level 2 producer group {target_group} model17 row {} could not allocate",
                        companion.index
                    ),
                });
                return;
            }
            self.session
                .state
                .live
                .activation
                .model17
                .insert(companion.index);
        }
        self.session
            .state
            .live
            .core
            .runtime
            .bind_authored_stage_entity(feature.index, source_slot);
        let mut activated_indices = vec![feature.index];
        if let Some(companion) = companion {
            activated_indices.push(companion.index);
        }
        self.push_dispatch_effect(Mc2DispatchEvent::AuthoredGroupActivated {
            pass,
            source_slot: producer_slot,
            group: target_group,
            authored_indices: activated_indices.into_boxed_slice(),
        });
        debug_assert!(
            self.arena
                .spell_pickups()
                .iter()
                .any(|source| source.source_entity_index == source_slot)
        );
        if target_group == 27 {
            debug_assert!(
                self.arena
                    .authored_model17()
                    .iter()
                    .any(|source| source.authored_index == 157)
            );
        }
    }
}
