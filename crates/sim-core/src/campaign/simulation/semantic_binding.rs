use super::{ResolvedSourceVisit, creature_dispatch, spell_dispatch};
use super::{SourceRoute, world_dispatch};
use crate::Position;
use crate::campaign::dispatch::ExistingHandler;
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::SemanticLevelBindings;
use crate::level_definition::{
    BuildingKind, ItemKind, MechanicKind, SceneryKind, SpellKind, SwitchKind, TilePosition,
};
use crate::native_world::{ArenaCursorRow, ArenaObjectKind, creatures};
use crate::native_world::{Mc2Simulation, NativeWorldError, RenderableMapSeed, Result};
use std::sync::Arc;

/// Read-only MC2 carrier and authored-definition data used to admit a source visit.
pub(super) struct SemanticSource<'a> {
    definition: &'a crate::campaign::state::CampaignDefinition,
    arena: &'a SourceArena,
    ordinary: &'a crate::native_world::SettlementState,
    spells: &'a crate::native_world::CampaignSpellState,
}

impl Mc2Simulation {
    /// Dispatch each imported item through its existing carrier.
    pub(super) fn visit_imported_item(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        let source = &self.session.state.live.arena.entities[usize::from(source_slot)];
        if crate::world::items::is_experience_scroll(source) {
            let live = &mut self.session.state.live;
            let award = (live.arena.slot_generation(source_slot) == 0)
                .then(|| self.session.definition.initial_experience_scroll_award(source_slot))
                .flatten()
                .ok_or_else(|| format!("experience scroll source slot {source_slot} has no package-authored reward"))?;
            let player = super::scenery::scroll_player(&live.arena, &live.core);
            return crate::world::items::visit_imported_scroll(
                &mut live.arena, &live.terrain, &mut live.shared_spells, source_slot, player, award,
            );
        }
        if (source.model, source.action) == (0, 0) {
            world_dispatch::validate_item(
                source_slot,
                self.item_kind_for_source_slot(source_slot),
                source.model,
                source.action,
                ExistingHandler::Class14Events,
            )?;
        }
        let live = &mut self.session.state.live;
        crate::world::items::visit_imported(&mut live.arena, &live.terrain, source_slot)
    }

    pub(super) fn semantic_source(&self) -> SemanticSource<'_> {
        let live = &self.session.state.live;
        SemanticSource {
            definition: &self.session.definition,
            arena: &live.arena,
            ordinary: &live.ordinary,
            spells: &live.shared_spells,
        }
    }

    pub(crate) fn bind_semantic_level_definition(&mut self, bindings: SemanticLevelBindings) {
        let mut definition = (*self.session.definition).clone();
        definition.bind_semantic_level(bindings);
        self.session.definition = Arc::new(definition);
    }

    pub(crate) fn replace_semantic_level_definition(
        &mut self,
        level: crate::level_definition::LevelDefinition,
    ) -> std::result::Result<(), String> {
        let mut definition = (*self.session.definition).clone();
        definition.replace_semantic_level(level)?;
        self.session.definition = Arc::new(definition);
        Ok(())
    }

    pub(crate) fn bind_frame_zero_switch_overlap_variant(
        &mut self,
        source_slot: u16,
        package_extent: u16,
        authored_extent: u16,
    ) -> std::result::Result<(), NativeWorldError> {
        let root_index = self
            .session
            .state
            .live
            .imported_switch_roots
            .iter()
            .position(|root| root.source_slot == source_slot)
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "semantic switch source slot {source_slot} has no imported overlap carrier"
                ))
            })?;
        let root = self.session.state.live.imported_switch_roots[root_index];
        if root.word_10.cast_unsigned() != package_extent {
            return Err(NativeWorldError::new(format!(
                "semantic switch source slot {source_slot} package overlap extent diverges: live {}, semantic {package_extent}",
                root.word_10
            )));
        }
        let package_half_extent = package_extent.wrapping_shl(8).cast_signed();
        let entity = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(source_slot))
            .filter(|entity| entity.active && entity.index == source_slot)
            .ok_or_else(|| {
                NativeWorldError::new(format!(
                    "semantic switch source slot {source_slot} lost its imported live row"
                ))
            })?;
        let live_half_width = i16::from_le_bytes(
            entity.record_bytes()[88..90]
                .try_into()
                .expect("imported switch half-width bytes"),
        );
        let live_half_depth = i16::from_le_bytes(
            entity.record_bytes()[90..92]
                .try_into()
                .expect("imported switch half-depth bytes"),
        );
        if live_half_width != package_half_extent || live_half_depth != package_half_extent {
            return Err(NativeWorldError::new(format!(
                "semantic switch source slot {source_slot} package overlap carrier diverges: live {live_half_width}/{live_half_depth}, semantic {package_half_extent}"
            )));
        }
        let authored_half_extent = authored_extent.wrapping_shl(8).cast_signed();
        entity.set_source_overlap_half_extents(authored_half_extent, authored_half_extent);
        self.session.state.live.imported_switch_roots[root_index].word_10 =
            authored_extent.cast_signed();
        Ok(())
    }

    pub(crate) fn creature_identity_for_source_slot(
        &self,
        source_slot: u16,
    ) -> Option<crate::campaign::source_arena::CreatureRuntimeIdentity> {
        self.semantic_source()
            .creature_identity_for_source_slot(source_slot)
    }

    pub(crate) fn scenery_kind_for_source_slot(&self, source_slot: u16) -> Option<SceneryKind> {
        self.semantic_source()
            .scenery_kind_for_source_slot(source_slot)
    }

    pub(super) fn item_kind_for_source_slot(&self, source_slot: u16) -> Option<ItemKind> {
        self.semantic_source()
            .item_kind_for_source_slot(source_slot)
    }

    pub(super) fn spell_kind_for_source_slot(&self, source_slot: u16) -> Option<SpellKind> {
        self.semantic_source()
            .spell_kind_for_source_slot(source_slot)
    }

    pub(super) fn building_kind_for_source_slot(
        &self,
        source_slot: u16,
        route: SourceRoute,
    ) -> Option<BuildingKind> {
        self.semantic_source()
            .building_kind_for_source_slot(source_slot, route)
    }

    pub(crate) fn switch_kind_for_source_slot(&self, source_slot: u16) -> Option<SwitchKind> {
        self.semantic_source()
            .switch_kind_for_source_slot(source_slot)
    }

    pub(super) fn mechanic_kind_for_source_slot(&self, source_slot: u16) -> Option<MechanicKind> {
        self.semantic_source()
            .mechanic_kind_for_source_slot(source_slot)
    }

    pub(super) fn countdown_arming_ticks_for_source_slot(
        &self,
        source_slot: u16,
    ) -> std::result::Result<i32, String> {
        let Some(level) = self.session.definition.semantic_level() else {
            return Ok(16);
        };
        let authored_record = self
            .session
            .state
            .live
            .arena
            .objects
            .authored_switch_producers
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .map(|source| source.authored_index);
        if let Some(ticks) = self
            .session
            .definition
            .switch_countdown_arming_ticks(authored_record, source_slot)
        {
            return i32::try_from(ticks).map_err(|_| {
                format!(
                    "countdown source slot {source_slot} arming delay {ticks} exceeds source width"
                )
            });
        }
        let entity_id = authored_record
            .and_then(|authored_record| {
                self.session
                    .definition
                    .mechanic_entity_for_authored_record(authored_record)
            })
            .or_else(|| {
                self.session
                    .definition
                    .mechanic_entity_for_initial_source_slot(source_slot)
            })
            .ok_or_else(|| {
                format!("countdown source slot {source_slot} has no package-bound semantic entity")
            })?;
        let ticks = level
            .entity(entity_id)
            .and_then(|entity| entity.absence_countdown())
            .ok_or_else(|| {
                format!(
                    "countdown source slot {source_slot} semantic entity {} has no countdown configuration",
                    entity_id.as_str()
                )
            })?
            .arming_ticks();
        i32::try_from(ticks).map_err(|_| {
            format!("countdown source slot {source_slot} arming delay {ticks} exceeds source width")
        })
    }

    pub(super) fn countdown_observed_creature_present(
        &self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
    ) -> std::result::Result<bool, String> {
        if self.session.definition.semantic_level().is_none() {
            // The pre-descriptor owner-export adapter has no semantic
            // definition to bind. Preserve its two private source selectors
            // until those compatibility callers move to the campaign package.
            let legacy_model = self
                .session
                .state
                .live
                .arena
                .entities
                .get(usize::from(source_slot))
                .filter(|source| {
                    source.active && source.class == 11 && source.model == 16 && source.action == 16
                })
                .map(|_| 3_usize)
                .or_else(|| {
                    self.session
                        .state
                        .live
                        .arena
                        .objects
                        .authored_switch_producers
                        .iter()
                        .find(|source| {
                            source.active
                                && source.source_entity_index == source_slot
                                && source.source_class == 11
                                && source.model == 17
                                && source.action == 17
                        })
                        .map(|_| 4_usize)
                })
                .ok_or_else(|| {
                    format!(
                        "legacy countdown source slot {source_slot} has no accepted MC2 selector"
                    )
                })?;
            return Ok(pass_start_class5_model_slots
                .get(legacy_model)
                .is_some_and(|slots| !slots.is_empty()));
        }
        let MechanicKind::AbsenceCountdown { creature } = self
            .mechanic_kind_for_source_slot(source_slot)
            .ok_or_else(|| {
                format!(
                    "countdown source slot {source_slot} has no package-derived semantic mechanic"
                )
            })?
        else {
            return Err(format!(
                "countdown source slot {source_slot} is not an absence countdown"
            ));
        };
        let model = self
            .session
            .definition
            .creature_model(creature)
            .ok_or_else(|| {
                format!(
                    "countdown source slot {source_slot} observes {}, but the package has no creature-model binding",
                    creature.as_str()
                )
            })?;
        Ok(pass_start_class5_model_slots
            .get(usize::from(model))
            .is_some_and(|slots| !slots.is_empty()))
    }

    /// Install an immutable authored start before the first source turn.
    pub(crate) fn apply_hosted_start(
        &mut self,
        start: sim_definition::authored_world::PlayerStart,
    ) -> Result<()> {
        let live = &mut self.session.state.live;
        let state = &mut live.core.state;
        if state.tick != 0 {
            return Err(NativeWorldError::new("authored start requires an unpublished world"));
        }
        let position = Position { x: start.x, y: start.y, z: start.z };
        let index = state.entity_index;
        let player = &mut live.arena.entities[usize::from(index)];
        if !player.active {
            return Err(NativeWorldError::new("hosted start needs the live local player"));
        }
        player.set_position(position);
        player.set_yaw(start.yaw);
        player.set_pitch(start.pitch & 2047);
        crate::world::effects::sync_position(
            &mut live.arena, &mut live.terrain, index, position, true, false,
        ).map_err(NativeWorldError::new)?;
        live.shared_spells.sync_player_entity_from_authority(&live.arena.entities[usize::from(index)]);
        state.position = position;
        state.yaw = start.yaw;
        state.pitch_accumulator = start.pitch;
        state.display_pitch = start.pitch & 2047;
        state.effective_pitch = state.display_pitch;
        live.player_spawn_positions.write_source_constructor(
            u16::from(live.core.runtime.local_player_slot) + 4, position,
        );
        crate::FlightWorld::set_source_predicted_position(&live.terrain, position);
        self.session.state.scratch.source_camera_pose = None;
        Ok(())
    }

    /// Move one imported source entity through the lossless Level 2 seam.
    /// Callers cannot create an entity or alter its class/model identity. The
    /// local player's flight state and entity projection are one public input
    /// carrier; keep them coherent so source overlap callbacks observe the
    /// same position whichever projection they use.
    pub fn set_entity_position(
        &mut self,
        entity_index: u16,
        position: Position,
    ) -> Result<()> {
        let Some(entity) = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(entity_index))
        else {
            return Err(NativeWorldError::new(format!(
                "Level 2 entity index {entity_index} is out of bounds"
            )));
        };
        let active = entity.active;
        entity.set_position(position);
        let canonical_entity = entity.clone();
        self.session
            .state
            .live
            .arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index,
                active,
                x: position.x,
                y: position.y,
            })
            .map_err(NativeWorldError::new)?;
        if entity_index == self.session.state.live.core.state.entity_index {
            self.session.state.live.core.state.position = position;
            self.session
                .state
                .live
                .shared_spells
                .sync_player_entity_from_authority(&canonical_entity);
        } else if let Some(slot) = self.human_slot_for_entity(entity_index) {
            let live = &mut self.session.state.live;
            if let Some(flight) = live.core.participant_flights[slot].as_deref_mut() {
                flight.state.position = position;
            }
            live.shared_spells.sync_player_entity_from_authority(&canonical_entity);
        }
        if let Some(root) = self
            .session
            .state
            .live
            .imported_switch_roots
            .iter_mut()
            .find(|root| root.source_slot == entity_index)
        {
            root.position = position;
        }
        if self
            .session
            .state
            .live
            .shared_spells
            .pickups()
            .iter()
            .any(|pickup| pickup.index == entity_index)
        {
            self.session
                .state
                .live
                .shared_spells
                .sync_pickup_from_authority(&canonical_entity);
        }
        Ok(())
    }

    /// Bind one package-imported class-5/model-3 root and its exact sixteen-row
    /// action-232 body chain to a semantic position and maximum life. The
    /// private package adapter has already joined the semantic entity to these
    /// source slots; this boundary revalidates every live reset carrier before
    /// atomically publishing position, health, and map membership.
    pub(crate) fn bind_imported_multipart_variant(
        &mut self,
        root_source_slot: u16,
        body_source_slots: &[u16],
        package_tile: TilePosition,
        authored_tile: TilePosition,
        package_max_life: i32,
        authored_max_life: i32,
    ) -> Result<()> {
        let live = &mut self.session.state.live;
        imported_multipart_variant(
            &mut live.arena,
            root_source_slot,
            body_source_slots,
            package_tile,
            authored_tile,
            package_max_life,
            authored_max_life,
        )
    }
}

fn imported_multipart_variant(
    arena: &mut SourceArena,
    root_source_slot: u16,
    body_source_slots: &[u16],
    package_tile: TilePosition,
    authored_tile: TilePosition,
    package_max_life: i32,
    authored_max_life: i32,
) -> Result<()> {
    const BODY_COUNT: usize = 16;
    if body_source_slots.len() != BODY_COUNT {
        return Err(NativeWorldError::new(format!(
            "multipart root source slot {root_source_slot} has {} bound body rows, expected {BODY_COUNT}",
            body_source_slots.len()
        )));
    }

    let entities = &arena.entities;
    let root = entities
        .get(usize::from(root_source_slot))
        .filter(|entity| {
            entity.active
                && entity.index == root_source_slot
                && entity.source_id == root_source_slot
                && entity.class == 5
                && entity.model == 3
                && entity.action == 31
                && entity.position.x >> 8 == package_tile.x
                && entity.position.y >> 8 == package_tile.y
                && entity.max_life == package_max_life
                && entity.life == package_max_life
        })
        .ok_or_else(|| {
            NativeWorldError::new(format!(
                "multipart root source slot {root_source_slot} diverges from its package carrier"
            ))
        })?;
    let root_z = root.position.z;
    let mut expected_slot = u16::from_le_bytes(
        root.record_bytes()[56..58]
            .try_into()
            .expect("entity record contains word-0x34"),
    );
    for &body_source_slot in body_source_slots {
        if body_source_slot != expected_slot {
            return Err(NativeWorldError::new(format!(
                "multipart root source slot {root_source_slot} body chain expected {expected_slot}, found {body_source_slot}"
            )));
        }
        let body = entities
                .get(usize::from(body_source_slot))
                .filter(|entity| {
                    entity.active
                        && entity.index == body_source_slot
                        && entity.source_id == root_source_slot
                        && entity.class == 5
                        && entity.model == 3
                        && entity.action == 232
                        && entity.position.z == root_z
                        && entity.max_life == package_max_life
                        && entity.life == package_max_life
                })
                .ok_or_else(|| {
                    NativeWorldError::new(format!(
                        "multipart root source slot {root_source_slot} body source slot {body_source_slot} diverges"
                    ))
                })?;
        expected_slot = u16::from_le_bytes(
            body.record_bytes()[56..58]
                .try_into()
                .expect("entity record contains word-0x34"),
        );
    }
    if expected_slot != 0 {
        return Err(NativeWorldError::new(format!(
            "multipart root source slot {root_source_slot} body chain does not terminate"
        )));
    }

    let delta_x = authored_tile.x.wrapping_sub(package_tile.x).wrapping_shl(8);
    let delta_y = authored_tile.y.wrapping_sub(package_tile.y).wrapping_shl(8);
    let family_slots = std::iter::once(root_source_slot)
        .chain(body_source_slots.iter().copied())
        .collect::<Vec<_>>();
    let targets = family_slots
        .iter()
        .map(|source_slot| {
            let position = entities[usize::from(*source_slot)].position;
            (
                *source_slot,
                Position {
                    x: position.x.wrapping_add(delta_x),
                    y: position.y.wrapping_add(delta_y),
                    z: position.z,
                },
            )
        })
        .collect::<Vec<_>>();
    let mut map_chains = arena.map_chains.clone();
    for (source_slot, position) in &targets {
        map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: *source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .map_err(NativeWorldError::new)?;
    }
    for (source_slot, position) in targets {
        let source = &mut arena.entities[usize::from(source_slot)];
        source.set_position(position);
        source.bind_frame_zero_max_life(authored_max_life);
    }
    arena.map_chains = map_chains;
    Ok(())
}

impl SemanticSource<'_> {
    fn mechanic_kind_for_source_slot(&self, source_slot: u16) -> Option<MechanicKind> {
        world_dispatch::mechanic(self.definition, self.arena, source_slot)
    }

    fn switch_kind_for_source_slot(&self, source_slot: u16) -> Option<SwitchKind> {
        world_dispatch::switch(self.definition, self.arena, source_slot)
    }

    fn building_kind_for_source_slot(
        &self,
        source_slot: u16,
        route: SourceRoute,
    ) -> Option<BuildingKind> {
        world_dispatch::building(
            self.definition,
            self.arena,
            source_slot,
            self.ordinary,
            route,
        )
    }

    fn spell_kind_for_source_slot(&self, source_slot: u16) -> Option<SpellKind> {
        world_dispatch::spell(self.definition, self.arena, source_slot)
    }

    fn item_kind_for_source_slot(&self, source_slot: u16) -> Option<ItemKind> {
        world_dispatch::item(self.definition, self.arena, source_slot)
    }

    fn scenery_kind_for_source_slot(&self, source_slot: u16) -> Option<SceneryKind> {
        world_dispatch::scenery(self.definition, self.arena, source_slot)
    }

    fn creature_identity_for_source_slot(
        &self,
        source_slot: u16,
    ) -> Option<crate::campaign::source_arena::CreatureRuntimeIdentity> {
        let identity = self.arena.creature_runtime_identity(
            source_slot,
            self.definition.initial_creature_bindings(),
            self.definition.authored_creature_bindings(),
        )?;

        if let crate::campaign::source_arena::CreatureRootOrigin::MorphSpell { holder_slot } =
            identity.origin
        {
            let source = self
                .arena
                .objects
                .bee_creatures()
                .iter()
                .find(|source| source.source_entity_index == source_slot)?;
            if source.active
                && !source.drawing_enabled
                && self.arena.objects.is_deferred_bee_reclaim(source_slot)
            {
                return Some(identity);
            }
            // Rival Morph callbacks update their raw holder, whereas the
            // local held spell uses its shared carrier. Death scattering
            // advances action12 to action13 without clearing word96; the
            // independently scheduled follower still runs its source tail.
            let holder = if self.spells.morph_holder_is_raw(holder_slot) {
                self.arena.entities.get(usize::from(holder_slot))
            } else {
                self.spells.pickup(holder_slot)
            };
            let current_birth = self.arena.handle(holder_slot).is_some_and(|holder| {
                self.arena.objects.morph.body_for_holder(holder) == Some(identity.handle)
            });
            return holder
                .filter(|holder| {
                    holder.active
                        && holder.class == 15
                        && holder.model == 4
                        && matches!(holder.action, 12 | 13)
                        && holder.source_word_96() == source_slot
                        && holder.source_spell_parent_entity_index() == source.parent_entity_index
                        && current_birth
                })
                .map(|_| identity);
        }

        Some(identity)
    }

    pub(super) fn validate_semantic_source_visit(
        &self,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
    ) -> std::result::Result<(), String> {
        // Legacy direct-selector sessions intentionally have no semantic
        // LevelDefinition. Semantic/raw consistency becomes authoritative
        // only after the package adapter binds that immutable definition.
        if self.definition.semantic_level().is_none() {
            return Ok(());
        }
        if self
            .arena
            .entities
            .get(usize::from(source_slot))
            .is_some_and(creatures::morph::is_body)
        {
            // These bodies are the products of an acquired Morph holder, not
            // independent authored creatures. Their parent and holder relation
            // is the source identity for the common controlled-body callback.
            let parent =
                self.arena.entities[usize::from(source_slot)].source_spell_parent_entity_index();
            return self.spells
                .holders
                .iter()
                .chain(self.spells.pickups())
                .chain(self.spells.dynamic_pickups())
                .any(|holder| {
                    holder.active
                        && holder.model == 4
                        && holder.action == 12
                        && holder.source_spell_parent_entity_index() == parent
                        && ({
                            let direct = holder.source_word_96() == source_slot;
                            #[cfg(test)]
                            if direct {
                                let arena = self.arena;
                                if let (Some(holder_handle), Some(body)) =
                                    (arena.handle(holder.index), arena.handle(source_slot))
                                {
                                    creatures::morph::observe_binding_admission(
                                        arena, holder_handle, body, holder.source_word_96(),
                                    );
                                }
                            }
                            direct
                        }
                            // Raw Morph controllers update their arena carrier;
                            // the shared pickup projection can retain word96=0.
                            // Check the current generation-bound birth relation.
                            || self.arena.handle(holder.index)
                                .and_then(|handle| self.arena.objects
                                    .morph.body_for_holder(handle))
                                .is_some_and(|body| {
                                    let current = body.source_slot == source_slot
                                        && self.arena.handle(source_slot) == Some(body);
                                    #[cfg(test)]
                                    if current {
                                        creatures::morph::observe_binding_admission(
                                            self.arena,
                                            self.arena.handle(holder.index)
                                                .expect("current holder was resolved for this binding"),
                                            body,
                                            holder.source_word_96(),
                                        );
                                    }
                                    current
                                })
                            || self.arena.entities[usize::from(source_slot)]
                                .drawing_disabled())
                })
                .then_some(())
                .ok_or_else(|| {
                    #[cfg(test)]
                    {
                        let arena = self.arena;
                        let row = &arena.entities[usize::from(source_slot)];
                        let handle = arena.handle(source_slot);
                        let current = handle.and_then(|handle| arena.resolve(handle)).map(|view| match view {
                            crate::campaign::source_arena::SourceEntityView::Imported(_) => "imported".to_owned(),
                            crate::campaign::source_arena::SourceEntityView::Dynamic(kind) => format!("dynamic:{kind:?}"),
                        });
                        let parent_row = arena.entities.get(usize::from(parent));
                        let holders = self.spells.holders().iter()
                            .chain(self.spells.pickups())
                            .chain(self.spells.dynamic_pickups())
                            .filter(|holder| holder.model == 4).take(8)
                            .map(|holder| (arena.handle(holder.index), holder.active, holder.class, holder.model,
                                holder.action, holder.source_spell_parent_entity_index(), holder.source_word_96(), holder.control_flags))
                            .collect::<Vec<_>>();
                        let bindings = arena.objects.morph.bodies.iter().take(8).collect::<Vec<_>>();
                        let census = arena.creature_runtime_census(&std::collections::BTreeMap::new(), &std::collections::BTreeMap::new());
                        let origin = census.entries().iter().find(|entry| entry.handle.source_slot == source_slot);
                        return format!("Morph body source slot {source_slot} lost its owning holder; guard handle={handle:?} current={current:?} packet={:?} parent={:?} holders={holders:?} bindings={bindings:?} origin={origin:?}",
                            (row.active, row.class, row.model, row.action, row.phase, row.record[77], row.source_id, row.source_word_96(), row.life, row.control_flags, row.position),
                            parent_row.map(|row| (arena.handle(row.index), row.active, row.class, row.model, row.action, row.source_id, row.control_flags)));
                    }
                    #[cfg(not(test))]
                    format!("Morph body source slot {source_slot} lost its owning holder")
                });
        }
        let creature_handler = matches!(
            visit.handler,
            ExistingHandler::GoatFamily
                | ExistingHandler::DragonFamily
                | ExistingHandler::BeeFamily
                | ExistingHandler::MultipartFamily
                | ExistingHandler::ArcherFamily
                | ExistingHandler::Model9Family
                | ExistingHandler::BuilderFamily
                | ExistingHandler::VillagerFamily
                | ExistingHandler::BuilderVillagerPostBuild
                | ExistingHandler::TraderFamily
                | ExistingHandler::FireflyFamily
                | ExistingHandler::Creature22
                | ExistingHandler::Creature24
                | ExistingHandler::Wyvern
                | ExistingHandler::Creature17
                | ExistingHandler::Creature18
                | ExistingHandler::Creature21
                | ExistingHandler::Creature27
                | ExistingHandler::FinalBoss
                | ExistingHandler::Creature23
                | ExistingHandler::Creature26
                | ExistingHandler::Creature28
                | ExistingHandler::Cymmerian
                | ExistingHandler::Spider
        );
        let semantic_creature = match visit.route {
            SourceRoute::Dynamic(ArenaCursorRow {
                kind:
                    ArenaObjectKind::AuthoredClass5
                    | ArenaObjectKind::BeeCreature
                    | ArenaObjectKind::HouseResident
                    | ArenaObjectKind::AuthoredClass5Model3Child
                    | ArenaObjectKind::AuthoredDragonPart,
                ..
            }) => self.creature_identity_for_source_slot(source_slot),
            SourceRoute::Goat => self.creature_identity_for_source_slot(source_slot),
            SourceRoute::Imported | SourceRoute::Villager => {
                self.arena.imported_creature_runtime_identity(
                    source_slot,
                    self.definition.initial_creature_bindings(),
                )
            }
            _ => None,
        };
        if semantic_creature.is_some()
            || matches!(
                visit.route,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredClass5
                        | ArenaObjectKind::BeeCreature,
                    ..
                })
            )
            || creature_handler
        {
            creature_dispatch::validate_creature(source_slot, semantic_creature, visit.handler)
                .map_err(|error| {
                    format!(
                        "{error}; handler={:?} route={:?} generation={} raw={:?} part={:?}",
                        visit.handler,
                        visit.route,
                        self.arena.slot_generation(source_slot),
                        self.arena
                            .entities()
                            .get(usize::from(source_slot))
                            .map(|row| (
                                row.class,
                                row.model,
                                row.action,
                                row.source_id,
                                row.active
                            )),
                        self.arena
                            .authored_dragon_parts()
                            .iter()
                            .find(|row| row.source_entity_index == source_slot)
                    )
                })?;
        }
        let semantic_scenery = self.scenery_kind_for_source_slot(source_slot);
        if semantic_scenery.is_some()
            || matches!(
                visit.route,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredTree,
                    ..
                })
            )
            || matches!(
                visit.handler,
                ExistingHandler::TreeLifecycle | ExistingHandler::StaticScenery
            )
        {
            world_dispatch::validate_scenery(source_slot, semantic_scenery, visit.handler)?;
        }
        if let SourceRoute::Dynamic(ArenaCursorRow {
            kind: ArenaObjectKind::AuthoredClass14,
            ..
        }) = visit.route
        {
            let source = self
                .arena
                .objects
                .authored_class14()
                .iter()
                .find(|source| source.active && source.source_entity_index == source_slot)
                .ok_or_else(|| {
                    format!("item source slot {source_slot} has no live class-14 carrier")
                })?;
            // Validate the package-bound item before selecting by its mutable
            // raw model: an ExperienceScroll cannot become an ExitPortal.
            let item_kind = self.item_kind_for_source_slot(source_slot);
            if item_kind.is_some() || source.model == 5 {
                world_dispatch::validate_item(
                    source_slot,
                    item_kind,
                    source.model,
                    source.action,
                    visit.handler,
                )?;
            }
            match (source.model, source.action, semantic_scenery) {
                (3, 8, Some(SceneryKind::ExitPortal)) | (4, 9, Some(SceneryKind::SecretPortal)) => {
                    world_dispatch::validate_scenery(source_slot, semantic_scenery, visit.handler)?
                }
                (5, _, _) => {}
                (model, action, kind) => {
                    return Err(format!(
                        "class-14 source slot {source_slot} has unsupported model/action {model}/{action} for semantic {kind:?}"
                    ));
                }
            }
        }
        if let SourceRoute::Dynamic(ArenaCursorRow {
            kind: ArenaObjectKind::SpellPickup,
            ..
        }) = visit.route
        {
            let source = self
                .arena
                .objects
                .spell_pickups()
                .iter()
                .find(|source| source.active && source.source_entity_index == source_slot)
                .ok_or_else(|| {
                    format!("spell source slot {source_slot} has no live pickup carrier")
                })?;
            let spell_kind = self.spell_kind_for_source_slot(source_slot);
            spell_dispatch::validate_spell(
                source_slot,
                spell_kind,
                spell_kind.and_then(|kind| self.definition.spell_family(kind)),
                source.family,
                visit.handler,
            )?;
        }
        if self.definition.semantic_level().is_some()
            && (matches!(visit.route, SourceRoute::House)
                || matches!(
                    visit.route,
                    SourceRoute::Dynamic(ArenaCursorRow {
                        kind: ArenaObjectKind::AuthoredModel45,
                        ..
                    })
                ))
        {
            let raw_action = match visit.route {
                SourceRoute::House => self
                    .ordinary
                    .houses()
                    .iter()
                    .find(|house| house.active && house.entity_index == source_slot)
                    .map(|house| house.action),
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredModel45,
                    ..
                }) => self
                    .arena
                    .objects
                    .authored_model45()
                    .iter()
                    .find(|source| source.active && source.source_entity_index == source_slot)
                    .map(|source| source.action),
                _ => None,
            }
            .ok_or_else(|| format!("building source slot {source_slot} has no live carrier"))?;
            world_dispatch::validate_building(
                source_slot,
                self.building_kind_for_source_slot(source_slot, visit.route),
                visit.route,
                raw_action,
                visit.handler,
            )?;
        }
        if self.definition.semantic_level().is_some() {
            let semantic_switch = self.switch_kind_for_source_slot(source_slot);
            let raw_selector = match visit.route {
                SourceRoute::Imported | SourceRoute::ExitSwitch => self
                    .arena
                    .entities
                    .get(usize::from(source_slot))
                    .map(|source| (source.class, source.model, source.action)),
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredSwitchProducer,
                    ..
                }) => self
                    .arena
                    .objects
                    .authored_switch_producers()
                    .iter()
                    .find(|source| source.active && source.source_entity_index == source_slot)
                    .map(|source| (source.source_class, source.model, source.action)),
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredModel32,
                    ..
                }) => self
                    .arena
                    .objects
                    .authored_model32()
                    .iter()
                    .find(|source| source.active && source.source_entity_index == source_slot)
                    .map(|source| (source.source_class, source.model, source.action)),
                _ => None,
            };
            if let Some((raw_class, raw_model, raw_action)) = raw_selector
                && (semantic_switch.is_some()
                    || (raw_class == 11 && matches!(raw_model, 0..=15 | 18..=44)))
            {
                world_dispatch::validate_switch(
                    source_slot,
                    semantic_switch,
                    raw_class,
                    raw_model,
                    raw_action,
                    visit.handler,
                )?;
            }
        }
        Ok(())
    }
}
