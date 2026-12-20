//! Test support for the NightSpire mission adapter.

use crate::campaign::mc2_rules::archer::ARCHER_DECISION_CADENCE;
use crate::campaign::source_record::SourceEntityView;
use crate::level1_mission::source_pool::{SourceOccupant, bind_castle_association};
#[cfg(test)]
use crate::level1_mission::turn::GlobalRngTraceEntry;
use crate::level1_mission::{ENTITY_POOL_SIZE, Level1MissionState};
use crate::renderable_map_chain::RenderableMapSeed;
use crate::source_sprite_tmap::CastleDefenseShotError;
use crate::spells::castle::source::{
    CASTLE_STAGE_ONE_LEVEL, CASTLE_STAGE_ONE_LIFE, CASTLE_STAGE_ONE_MANA_CAPACITY,
    CastleBuildFootprint, castle_root_positions,
};
use crate::world::mana::{
    MANA_CARRIER_MAX_LIFE, MANA_CARRIER_MAX_MANA, MANA_CARRIER_SPEED, ManaCarrier,
};
use crate::{FlightState, FlightWorld, Position};

impl Level1MissionState {
    #[cfg(test)]
    pub(crate) fn configure_tracked_archer_for_test(&mut self, slot: u16, house: u16) {
        let resident = self.dynamic_residents[usize::from(slot)]
            .as_mut()
            .expect("test Archer must exist");
        assert_eq!((resident.model, resident.action), (4, 33));
        resident.target_entity_index = house;
        resident.phase = ARCHER_DECISION_CADENCE;
        resident.actual_speed = 0;
    }

    #[cfg(test)]
    pub(crate) fn source_free_stack_for_test(&self) -> &[u16] {
        &self.arena.pool.free_stack
    }

    #[cfg(test)]
    pub(crate) fn spawn_player_death_marker_for_test(
        &mut self,
        player: &FlightState,
    ) -> Option<u16> {
        let marker = self.allocate_player_death_marker(player)?;
        let source_entity_index = marker.source_entity_index;
        self.player_death_marker = Some(marker);
        Some(source_entity_index)
    }

    #[cfg(test)]
    pub(crate) fn spawn_castle_association_for_test(
        &mut self,
        owner_entity_index: u16,
        position: Position,
    ) -> Option<u16> {
        let association_id = self.next_effect_id;
        let source_entity_index =
            self.allocate_source_slot(SourceOccupant::CastleAssociation(association_id))?;
        bind_castle_association(
            source_entity_index,
            &mut self.arena.slots,
            &mut self.castle_associations,
            &mut self.next_effect_id,
            self.global_rng,
            owner_entity_index,
            position,
        );
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("Castle association source slot fits the source map");
        Some(source_entity_index)
    }

    #[cfg(test)]
    pub(crate) fn admit_linked_dynamic_light_for_test(
        &mut self,
        source_entity_index: u16,
        position: Position,
    ) -> Option<u8> {
        self.dynamic_lighting
            .admit(true, true, source_entity_index, position, 128, 7, true)
    }

    #[cfg(test)]
    pub(crate) const fn dynamic_lighting_rng_for_test(&self) -> u32 {
        self.dynamic_lighting.rng()
    }

    #[cfg(test)]
    pub(crate) fn global_rng_trace(&self) -> &[GlobalRngTraceEntry] {
        &self.global_rng_trace
    }

    #[cfg(test)]
    pub(crate) fn clear_global_rng_trace(&mut self) {
        self.global_rng_trace.clear();
        self.global_rng_trace_current_pass = 0;
        self.global_rng_trace_next_pass = 0;
    }

    #[cfg(test)]
    pub(crate) fn reveal_player_source_sprite_for_test(&mut self, player_entity_index: u16) {
        self.arena.slots[usize::from(player_entity_index)].control_flags &= !0x21;
    }

    #[cfg(test)]
    pub(crate) fn replace_source_tuple_for_test(
        &mut self,
        source_entity_index: u16,
        class: u8,
        model: u8,
        action: u8,
    ) {
        let source = &mut self.arena.slots[usize::from(source_entity_index)];
        (source.class, source.model, source.action) = (class, model, action);
    }

    #[cfg(test)]
    pub(crate) fn set_source_no_draw_for_test(&mut self, source_entity_index: u16) {
        self.arena.slots[usize::from(source_entity_index)].control_flags |= 1;
    }

    #[cfg(test)]
    pub(super) fn step_projectiles<W: FlightWorld>(&mut self, world: &W, player: &FlightState) {
        let slots = self
            .projectiles
            .iter()
            .filter(|projectile| projectile.active())
            .map(|projectile| projectile.source_entity_index())
            .collect::<Vec<_>>();
        for slot in slots {
            self.step_projectile_slot(world, player, slot);
        }
    }

    #[cfg(test)]
    pub(crate) fn fire_castle_defense_shot_for_test(
        &mut self,
        player: &FlightState,
        controller_source_entity_index: u16,
        target: SourceEntityView,
        spell_family: u8,
        subspell: u8,
    ) -> Result<u16, CastleDefenseShotError> {
        self.begin_source_turn_at(player.position);
        let source_views = self.source_entity_views(player, &[target]);
        self.prepare_source_dispatch_views(player, &source_views, controller_source_entity_index);
        let controller_index = self
            .castle_defense_controllers
            .iter()
            .position(|controller| controller.source_entity_index == controller_source_entity_index)
            .expect("test controller is a live production allocation");
        let mut controller = self.castle_defense_controllers[controller_index];
        controller.target_entity_index = target.source_entity_index;
        controller.shot_family = spell_family;
        controller.shot_subspell = subspell;
        controller.shots_remaining = 1;
        controller.action_state = 8;
        let shot_count = self.castle_defense_shots.len();
        self.fire_castle_defense_shot(&mut controller)?;
        self.castle_defense_controllers[controller_index] = controller;
        Ok(self.castle_defense_shots[shot_count].source_entity_index)
    }

    /// Test-only stable fixture for systems whose subject is shelter, damage,
    /// or carrier behavior rather than construction ordering.
    #[cfg(test)]
    pub(super) fn install_stable_stage_one_fixture<W: FlightWorld>(
        &mut self,
        world: &W,
        position: Position,
        owner_entity_index: u16,
    ) {
        let footprint = self
            .castle_stage_one_footprint
            .clone()
            .unwrap_or_else(CastleBuildFootprint::synthetic_stage_one);
        self.castle_stage_one_footprint = Some(footprint.clone());
        let (castle_position, construction_anchor) =
            castle_root_positions(world, &footprint, position);
        let (castle_presentation_id, castle_source_entity_index) = self
            .allocate_effect_source(SourceOccupant::CastleRoot)
            .expect("stable fixture Castle root");
        self.arena.slots[usize::from(castle_source_entity_index)].phase =
            castle_source_entity_index as u8;
        self.castle_exists = true;
        self.castle_source_entity_index = castle_source_entity_index;
        self.castle_presentation_id = castle_presentation_id;
        self.castle_owner_entity_index = owner_entity_index;
        self.castle_action = 4;
        self.castle_build_state = 0;
        self.castle_level = CASTLE_STAGE_ONE_LEVEL;
        self.castle_position = castle_position;
        self.castle_construction_anchor = construction_anchor;
        self.castle_life = CASTLE_STAGE_ONE_LIFE;
        self.castle_max_life = CASTLE_STAGE_ONE_LIFE;
        self.castle_mana = 0;
        self.castle_mana_capacity = CASTLE_STAGE_ONE_MANA_CAPACITY;
        self.castle_association_owner_entity_index = 0;
        self.castle_association_timer = 0;
        let carrier_slot = self
            .allocate_mana_carrier_source()
            .expect("stable fixture mana carrier");
        self.arena.slots[usize::from(carrier_slot)].phase = carrier_slot as u8;
        let entity_rng = self.arena.slots[usize::from(carrier_slot)].entity_rng;
        self.mana_carrier = Some(ManaCarrier {
            id: u32::from(carrier_slot),
            source_entity_index: carrier_slot,
            entity_rng,
            owner_entity_index,
            position: castle_position,
            yaw: 0,
            pitch: 0,
            speed: MANA_CARRIER_SPEED,
            life: MANA_CARRIER_MAX_LIFE,
            max_life: MANA_CARRIER_MAX_LIFE,
            max_mana: MANA_CARRIER_MAX_MANA,
            target_sphere_id: 0,
            carried_mana: 0,
            returning_to_castle: false,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            active: true,
        });
    }

    #[cfg(test)]
    pub(super) fn step_mana_spheres<W: FlightWorld>(
        &mut self,
        world: &W,
        player_entity_index: u16,
    ) {
        let slots = self
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active)
            .map(|sphere| sphere.source_entity_index)
            .collect::<Vec<_>>();
        for slot in slots {
            self.step_mana_sphere_slot(world, player_entity_index, slot);
        }
    }

    #[cfg(test)]
    pub(super) fn step_mana_carrier<W: FlightWorld>(&mut self, world: &W) {
        let Some(source_slot) = self
            .mana_carrier
            .as_ref()
            .filter(|carrier| carrier.active)
            .map(|carrier| carrier.source_entity_index)
        else {
            return;
        };
        self.step_mana_carrier_slot(world, source_slot);
    }

    #[cfg(test)]
    pub(super) fn step_switches(&mut self, player: &FlightState) {
        for source_slot in 1..ENTITY_POOL_SIZE {
            let source_slot = u16::try_from(source_slot).expect("entity source slot fits u16");
            self.step_switch_slot(player, source_slot);
        }
    }

    #[cfg(test)]
    pub(super) fn step_switch_slot(&mut self, player: &FlightState, source_slot: u16) {
        self.step_switch_slot_with_world(None, player, source_slot);
    }

    #[cfg(test)]
    pub(super) fn activate_group_with_consume(&mut self, group: i16, consume: bool) {
        self.activate_group_with_consume_impl(None, group, consume);
    }

    #[cfg(test)]
    pub(super) fn allocation_slot(&self, authored_index: u16) -> Option<u16> {
        self.authored_allocations
            .iter()
            .find(|allocation| allocation.authored_index == authored_index)
            .map(|allocation| allocation.source_entity_index)
    }
}
