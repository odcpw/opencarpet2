use super::world_dispatch;
use crate::campaign::source_arena::SourceArena;
use crate::campaign::state::CanonicalRuntimeState;
use crate::native_world::{
    AuthoredFeature, HouseState, AuthoredItemSource, AuthoredTreeSource,
    SettlementState, Mc2Simulation, SessionTerrain,
    ParticleParameter, RenderableMapSeed, campaign_shared_families, cave_features, creatures,
};
use crate::{FlightWorld, Position};

impl Mc2Simulation {
    /// Materialize one authored class-14 subtype-3/5 row through the pinned
    /// generic constructor.  This is deliberately an explicit production
    /// seam: groups 5/28/31 still need their switch/objective trigger logic,
    /// but once that logic selects a row this path performs the real arena
    /// allocation and map linkage.
    pub fn allocate_authored_class14(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredItemSource> {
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
                    && feature.kind == 14
                    && matches!(feature.subtype, 3 | 4 | 5)
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        let experience_award = if feature.subtype == 5 {
            Some(
                i32::try_from(
                    self.session
                        .definition
                        .authored_experience_scroll_award(feature.index)?,
                )
                .ok()?,
            )
        } else {
            None
        };
        self.session.state.live.arena.allocate_authored_class14(
            authored_index,
            u8::try_from(feature.subtype).ok()?,
            experience_award,
            feature.activation_group,
            feature.stage_tag,
            position,
        )
    }

    /// Materialize one authored class-2/model-0/action-0 tree through the
    /// pinned `AddTree_4AC40` constructor. The authored-group scan owns the
    /// producer timing; this seam owns the exact authored position lookup and
    /// shared arena/map allocation for every package group.
    pub fn allocate_authored_tree(
        &mut self,
        authored_index: u16,
    ) -> Option<AuthoredTreeSource> {
        let feature = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .copied()
            .find(|feature| {
                feature.index == authored_index && feature.kind == 2 && feature.subtype == 0
            })?;
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        crate::campaign::world_placements::allocate_tree(
            &mut self.session.state.live,
            &self.session.definition.presentation.particles,
            authored_index,
            position,
        )
    }

    /// Materialize one qualified Level 1 group-13-through-32 House through
    /// the same numeric arena, typed House family and map chain used by the
    /// ordinary class-10 handler.
    pub(super) fn allocate_level_one_authored_house(
        &mut self,
        feature: AuthoredFeature,
    ) -> Option<u16> {
        let live = &mut self.session.state.live;
        world_dispatch::construct_house(
            feature,
            &self.session.definition,
            &mut live.arena,
            &live.terrain,
            &mut live.ordinary,
        )
    }

    /// Authored vaults use the ordinary BUILD-to-House lifecycle. Their
    /// selector and demolition successor come from the retained owner bank.
    pub(super) fn allocate_authored_vault(&mut self, feature: AuthoredFeature) -> Option<u16> {
        let slot = self.allocate_authored_house_construction(
            feature.index,
            u8::try_from(feature.parameter_1).ok()?,
            u8::try_from(feature.parameter_2).ok()?,
            feature.world_position(0),
            None,
        )?;
        self.session
            .state
            .live
            .core
            .runtime
            .bind_authored_stage_entity(feature.index, slot);
        Some(slot)
    }

    pub(super) fn allocate_authored_house_construction(
        &mut self,
        authored_record: u16,
        selector: u8,
        reward_group: u8,
        candidate: Position,
        base_z: Option<i16>,
    ) -> Option<u16> {
        let live = &mut self.session.state.live;
        authored_house_construction(
            &mut live.arena,
            &mut live.terrain,
            &mut live.ordinary,
            &mut live.core,
            authored_record,
            selector,
            reward_group,
            candidate,
            base_z,
        )
    }

    /// Materialize one authored class-2/model-1/action-3 stone through the
    /// shared lossless source arena. The authored-group producer owns when
    /// this constructor runs; the ordinary numeric scheduler owns its
    /// callback, phase epilogue, and any later reclaim.
    pub(super) fn allocate_authored_stone_feature(
        &mut self,
        feature: AuthoredFeature,
    ) -> Option<u16> {
        if (feature.kind, feature.subtype) != (2, 1) {
            return None;
        }
        let position = feature.world_position(
            self.canonical_terrain()
                .ground_height(feature.world_position(0)),
        );
        self.session.state.live.allocate_world_stone(
            &self.session.definition.presentation.particles,
            position,
        )
    }
}

impl crate::native_world::Mc2LiveState {
    pub(crate) fn allocate_hosted_house(
        &mut self,
        authored_record: u16,
        position: Position,
        template: crate::level_definition::HouseConstructionDefinition,
    ) -> Option<u16> {
        let slot = world_dispatch::construct_grouped_house(
            &mut self.arena, &self.terrain, &mut self.ordinary, authored_record, 0, position,
            template.life_mana_scalar(), template.construction_visits(),
        )?;
        self.ordinary.publish_house_source(&mut self.arena, slot);
        Some(slot)
    }

    /// Ordinary AddStone shares its source allocation and link writes with
    /// hosted placement at the same pre-schedule reset boundary.
    pub(crate) fn allocate_world_stone(
        &mut self,
        particles: &[ParticleParameter],
        position: Position,
    ) -> Option<u16> {
        let particle = *particles.get(79)?;
        let particle_pose = campaign_shared_families::ParticlePose {
            animation_limit: campaign_shared_families::particle_animation_limit(
                particle.render_mode,
            )?,
            array_yaw: i16::try_from(particle.rotation_speed / 2).ok()?,
            array_pitch: i16::try_from(particle.speed / 2).ok()?,
            array_roll: i16::try_from(particle.speed / 2).ok()?,
            array_fov: i16::try_from(particle.rotation_speed / 2).ok()?,
        };

        let source_slot = self.arena.objects.allocate_slot()?;
        let entity_rng = self.arena.objects.new_event_rng(source_slot);
        if self
            .arena
            .objects
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.arena.objects.release_slot(source_slot, None);
            return None;
        }
        let map_links = (
            self.arena.objects.map_chains.old_map_entity(source_slot),
            self.arena.objects.map_chains.next_entity(source_slot),
        );
        let old_head_is_dynamic = self
            .arena
            .objects
            .live_arena_slots()
            .iter()
            .any(|(slot, _)| *slot == map_links.0);
        self.arena
            .objects
            .source_rng
            .insert(source_slot, entity_rng);
        self.arena.entities[usize::from(source_slot)] =
            campaign_shared_families::construct_stone_source(
                source_slot,
                entity_rng,
                position,
                map_links,
                particle_pose,
            );
        // AddEventToMap head-inserts the new row and updates the prior raw
        // head's link toward it. Typed dynamic heads retain that link in the
        // canonical map-chain carrier instead of a stale imported record.
        if map_links.0 != 0
            && !old_head_is_dynamic
            && let Some(old_head) = self
                .arena
                .entities
                .get_mut(usize::from(map_links.0))
                .filter(|entity| entity.active)
        {
            old_head.record[28..30].copy_from_slice(&source_slot.to_le_bytes());
        }
        Some(source_slot)
    }
}

fn authored_house_construction(
    arena: &mut SourceArena,
    terrain: &mut SessionTerrain,
    ordinary: &mut SettlementState,
    core: &mut CanonicalRuntimeState,
    authored_record: u16,
    selector: u8,
    reward_group: u8,
    candidate: Position,
    base_z: Option<i16>,
) -> Option<u16> {
    let parameter = *ordinary.house_parameters.get(&selector)?;
    let footprint = ordinary.house_build_footprints.get(&selector)?.clone();
    let (width, height) = (footprint.width, footprint.height);
    let mut position = creatures::settlements::builder_house_position(
        &*terrain,
        candidate,
        creatures::settlements::BuilderBuildingSpec {
            sprite_width: 0,
            sprite_height: 0,
            footprint_width: width,
            footprint_height: height,
        },
    );
    if let Some(z) = base_z {
        position.z = z;
    }
    let (slot, rng) = arena.allocate_authored_house_slot(authored_record, position)?;
    let mut source = cave_features::new_event(slot, rng, position);
    crate::house::bind_startup_construction(
        &mut source,
        selector,
        parameter,
        &footprint,
        u16::from(width) * u16::from(height) * 4,
    );
    source.record[69] = reward_group;
    let house = match HouseState::from_construction_snapshot(&source, parameter) {
        Ok(house) => house,
        Err(_) => {
            arena.rollback_authored_house_slot(slot);
            return None;
        }
    };
    if ordinary.houses.insert_builder_house(house).is_err() {
        arena.rollback_authored_house_slot(slot);
        return None;
    }
    arena.entities[usize::from(slot)] = source;
    ordinary.publish_house_source(&mut *arena, slot);
    if selector == 68 {
        assert!(
            core.runtime.set_registered_protection_slot(slot),
            "validated runtime retains source word3654A"
        );
    }
    Some(slot)
}
