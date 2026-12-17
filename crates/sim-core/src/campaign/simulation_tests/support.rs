//! Fixture access to the MC2 simulator for campaign regression tests.

use super::{
    ARCHER_CHILD_DAMAGE_RECEIPTS, ArcherChildDamageReceipt, CF10_PRODUCTION_SCHEDULE_RECEIPTS,
    CREATURE17_TRACE, Creature17Trace, FIREFLY_ATTACK_TRACE, FireflyAttackTrace,
    ResolvedSourcePlan, MODEL9_CALLBACK_TRACE, MODEL9_CONVERSION_RECEIPTS,
    Model9CallbackReceipt, Model9ConversionReceipt, TRANSPORT_AUDIO_TRACE,
    TransportAudioBoundaryReceipt,
};
use crate::campaign::schedule::ScheduleReceipt;
use crate::campaign::source_arena::SourceEntityHandle;
use crate::campaign::state::SemanticLevelBindings;
use crate::level_definition::{CreatureKind, ObjectiveCondition};
use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;
use crate::native_world::{
    BeeCreatureRuntime, CastleBuildFootprint, EntitySnapshot, HouseStepEvent,
    LEVEL2_NYPHUR_ENTITY_INDEX, ImportedCreature, AuthoredModel6Source,
    AuthoredModel13Source, AuthoredModel22Source, AuthoredModel45Source,
    DolmenStep, WorldObjectState, SettlementState,
    CampaignSpellState, SpeedPickupStep, Mc2Simulation, RenderableMapSeed, Result,
    SessionTerrain, SpellHolderAcquisitionOutcome, VillagerStepEffect, area_damage,
    campaign_shared_families, creatures, economy,
    possession_guidance_target_top, source_target,
};
use crate::{FlightEvent, Position};
use std::sync::Arc;

pub(crate) struct WorldObjectTestView<'a> {
    session: &'a mut Mc2Simulation,
}

impl std::ops::Deref for WorldObjectTestView<'_> {
    type Target = WorldObjectState;

    fn deref(&self) -> &Self::Target {
        &self.session.session.state.live.arena.objects
    }
}

impl std::ops::DerefMut for WorldObjectTestView<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session.session.state.live.arena.objects
    }
}

macro_rules! terrain_method {
    ($name:ident, ($($arg:ident : $ty:ty),* $(,)?) -> $ret:ty) => {
        pub(crate) fn $name(&mut self, $($arg: $ty),*) -> $ret {
            self.with_terrain(|economy, terrain| economy.$name($($arg),*, terrain))
        }
    };
}

impl WorldObjectTestView<'_> {
    pub(crate) fn step_authored_model59_slot(&mut self, source_slot: u16) -> bool {
        if !self
            .session
            .world_objects()
            .authored_model59()
            .iter()
            .any(|row| row.active && row.source_entity_index == source_slot)
        {
            return false;
        }
        self.session
            .step_effect_source_slot_for_test(source_slot)
            .expect("checkpoint callback uses the production scheduler adapter");
        true
    }

    fn with_terrain<R>(
        &mut self,
        callback: impl FnOnce(&mut WorldObjectState, &mut SessionTerrain) -> R,
    ) -> R {
        let live = &mut self.session.session.state.live;
        callback(&mut live.arena.objects, &mut live.terrain)
    }

    pub(crate) fn reset(self) {
        self.session.reset();
    }

    pub(crate) fn hide_authored_class5_rows_for_test(&mut self, authored_indices: &[u16]) -> usize {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .hide_authored_class5_rows_for_test(authored_indices)
    }

    pub(crate) fn stage_authored_bee_terminal_hide_for_test(
        &mut self,
        authored_indices: &[u16],
    ) -> usize {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_authored_bee_terminal_hide_for_test(authored_indices)
    }

    pub(crate) fn retire_authored_multipart_prerequisite_for_test(
        &mut self,
        authored_index: u16,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .retire_authored_multipart_prerequisite_for_test(authored_index)
    }

    pub(crate) fn stage_authored_worm_child_mailbox_for_test(
        &mut self,
        authored_index: u16,
        child_ordinal: u8,
        attacker_slot: u16,
        damage: i32,
    ) -> Option<(u16, u16)> {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_authored_worm_child_mailbox_for_test(
                authored_index,
                child_ordinal,
                attacker_slot,
                damage,
            )
    }

    pub(crate) fn stage_archer_mailbox_damage_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_archer_mailbox_damage_for_test(source_slot, attacker_slot, damage)
    }

    pub(crate) fn stage_dragon_mailbox_damage_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .submit_authored_dragon_damage(source_slot, damage, attacker_slot)
    }

    pub(crate) fn stage_dragon_part_position_for_test(
        &mut self,
        source_slot: u16,
        position: crate::Position,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_authored_dragon_part_position_for_test(source_slot, position)
    }

    pub(crate) fn stage_bee_mailbox_damage_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .submit_authored_bee_damage(source_slot, damage, attacker_slot)
    }

    pub(crate) fn stage_trader_mailbox_damage_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_trader_mailbox_damage_for_test(source_slot, attacker_slot, damage)
    }

    pub(crate) fn stage_authored_worm_attack_for_test(
        &mut self,
        authored_index: u16,
        target_slot: u16,
    ) -> Option<u16> {
        let target = self
            .session
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(target_slot))?
            .clone();
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .stage_authored_worm_attack_for_test(authored_index, target)
    }

    pub(crate) fn exhaust_new_event_capacity_for_test(&mut self) -> Option<u16> {
        let baseline_slot = std::sync::Arc::make_mut(&mut self.session.session.baseline)
            .arena
            .objects
            .exhaust_new_event_capacity_for_test();
        let live_slot = self
            .session
            .session
            .state
            .live
            .arena
            .objects
            .exhaust_new_event_capacity_for_test();
        live_slot.or(baseline_slot)
    }

    pub(crate) fn restore_new_event_slot_for_test(&mut self, source_slot: u16) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .restore_new_event_slot_for_test(source_slot)
    }

    pub(crate) fn step_castle_action(&mut self, castle_slot: u16) -> bool {
        let reset_free_slots = self
            .session
            .session
            .baseline
            .arena
            .objects
            .slots
            .free_slots
            .clone();
        let remove_rival_castle_spell = self
            .session
            .session
            .definition
            .source_terrain_graphics_flags()
            & 4
            != 0;
        let live = &mut self.session.session.state.live;
        live.arena.rebuild_possession_guidance_source_slots();
        let lists = area_damage::capture_effect_lists(&mut live.arena, None);
        live.step_castle_action_with_player_state(
            castle_slot,
            &reset_free_slots,
            remove_rival_castle_spell,
            None,
            lists.mana_chain(),
        )
    }

    terrain_method!(allocate_authored_archer,
        (authored_index: u16, position: Position) -> Option<ImportedCreature>);
    pub(crate) fn allocate_authored_class5(
        &mut self,
        authored_index: u16,
        model: u8,
        position: Position,
    ) -> Option<ImportedCreature> {
        let live = &mut self.session.session.state.live;
        if model == 3 {
            creatures::worm::dynamic::construct_authored(
                &mut live.arena,
                &mut live.terrain,
                authored_index,
                position,
                crate::level_definition::WORM_PROPERTIES.max_life,
                &self.session.session.definition.presentation.particles,
            )
        } else {
            live.arena
                .allocate_authored_class5(authored_index, model, position, &live.terrain)
        }
    }
    terrain_method!(allocate_authored_model6,
        (authored_index: u16, position: Position) -> Option<AuthoredModel6Source>);
    terrain_method!(allocate_authored_model13,
        (authored_index: u16, position: Position) -> Option<AuthoredModel13Source>);
    terrain_method!(allocate_authored_model22,
        (authored_index: u16, axis_position: Position, position: Position) -> Option<AuthoredModel22Source>);
    terrain_method!(allocate_authored_model45,
        (authored_index: u16, target_group: u16, parameter_1: u16, position: Position) -> Option<AuthoredModel45Source>);
    terrain_method!(allocate_authored_trader,
        (authored_index: u16, position: Position, max_life: i32) -> Option<ImportedCreature>);
    terrain_method!(acquire_authored_bee_target,
        (source_slot: u16, candidates: &[(u16, Position, u32)]) -> Option<u16>);
    terrain_method!(build_castle,
        (position: Position, owner_entity_index: u16) -> Option<u16>);
    terrain_method!(build_castle_with_footprint,
        (projectile_position: Position, owner_entity_index: u16, footprint: &CastleBuildFootprint) -> Option<u16>);
    terrain_method!(complete_castle_construction,
        (castle_slot: u16) -> bool);
    terrain_method!(maintain_castle_defenders,
        (castle_slot: u16) -> ());
    terrain_method!(spawn_castle_projectile,
        (projectile_position: Position, owner_entity_index: u16, holder_entity_index: u16, player_yaw: i16, player_next_entity: i16, player_actual_speed: i16) -> Option<u16>);
    terrain_method!(spawn_castle_projectile_with_payload,
        (payload: economy::castle_projectile::CastleProjectileLaunchPayload, holder_entity_index: u16, player_actual_speed: i16) -> Option<u16>);
    terrain_method!(spawn_mana_sphere_from_death,
        (source_entity_index: u16, position: Position, source_yaw: i16, source_rng_after_death: u16, mana: i32, owner_entity_index: u16) -> Option<u32>);
    terrain_method!(spawn_mana_spheres_from_death,
        (source_entity_index: u16, position: Position, source_yaw: i16, source_rng_after_death: u16, mana: i32, owner_entity_index: u16, use_mana_fraction: bool) -> Vec<u32>);
    terrain_method!(step_authored_bee_death_tail,
        (source: &mut BeeCreatureRuntime) -> ());
    terrain_method!(step_authored_bee_slot,
        (source_slot: u16, target_position: Option<Position>) -> bool);
    terrain_method!(step_authored_class5_slot,
        (source_slot: u16) -> bool);
    terrain_method!(step_authored_model6_slot,
        (source_slot: u16) -> bool);
    terrain_method!(step_authored_model76_slot,
        (source_slot: u16) -> bool);
    terrain_method!(step_authored_model13_slot,
        (source_slot: u16) -> bool);
    terrain_method!(step_castle_defender_slot,
        (source_slot: u16) -> bool);
    terrain_method!(step_castle_projectile_slot,
        (source_slot: u16, entities: &[EntitySnapshot]) -> bool);
    terrain_method!(step_carrier_to_castle,
        (carrier_slot: u16, position: Position) -> bool);
    terrain_method!(step_model13_spawned_child_slot,
        (source_slot: u16) -> bool);
    pub(crate) fn step_model59_smoke_child_slot(&mut self, source_slot: u16) -> bool {
        if !self
            .session
            .world_objects()
            .model59_smoke_children()
            .iter()
            .any(|row| row.active && row.source_entity_index == source_slot)
        {
            return false;
        }
        self.session
            .step_effect_source_slot_for_test(source_slot)
            .expect("checkpoint smoke uses the canonical source callback");
        true
    }
    terrain_method!(step_model6_spawned_child_slot,
        (source_slot: u16) -> bool);
    pub(crate) fn step_possession_projectile_slot(&mut self, source_slot: u16) -> bool {
        let live = &mut self.session.session.state.live;
        let slots = live
            .ordinary
            .houses()
            .iter()
            .map(|house| house.entity_index)
            .collect::<Vec<_>>();
        live.arena
            .objects
            .step_possession_projectile_slot(
                source_slot,
                &live.terrain,
                live.ordinary.houses(),
                &slots,
                &live.arena.entities,
            )
            .live
    }

    pub(crate) fn step_possession_effect_slot(&mut self, source_slot: u16) -> bool {
        let live = &mut self.session.session.state.live;
        live.arena
            .objects
            .step_possession_effect_slot(source_slot, &mut live.ordinary.houses)
    }
    pub(crate) fn step_mana_sphere_slot(&mut self, sphere_slot: u16) -> bool {
        self.session
            .step_mana_sphere_source_slot(sphere_slot)
            .expect("qualified player colors remain valid during sphere dispatch")
    }
    terrain_method!(step_mana_carrier_slot,
        (carrier_slot: u16) -> bool);

    pub(crate) fn set_castle_mana_prerequisite_for_test(
        &mut self,
        castle_slot: u16,
        mana: i32,
    ) -> bool {
        self.session
            .session
            .state
            .live
            .arena
            .objects
            .set_castle_mana_prerequisite_for_test(castle_slot, mana)
    }

    pub(crate) fn step_model17_spawned_child_slot(&mut self, source_slot: u16) -> bool {
        let live = &mut self.session.session.state.live;
        live.arena
            .objects
            .step_model17_spawned_child_slot(source_slot, &live.terrain)
            .live
    }

    pub(crate) fn step_castle_child_terminal_slot(&mut self, source_slot: u16) -> bool {
        let live = &mut self.session.session.state.live;
        if crate::native_world::castle_defense::is_controller(&live.arena, source_slot) {
            let context = source_target::Context {
                spells: Some(&live.shared_spells),
                collision_shapes: self.session.session.definition.collision_shapes(),
                ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
            };
            let step = crate::native_world::castle_defense::step(
                &mut live.arena,
                &mut live.terrain,
                &self.session.session.definition.presentation.particles,
                context,
                source_slot,
                live.core.state.entity_index,
            )
            .expect("actual Castle controller callback");
            if let Some((entity_index, sound_id)) = step.sound {
                live.shared_spells
                    .emit_flight_effect(FlightEvent::PrepareSound {
                        #[cfg(test)]
                        audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                        entity_index,
                        player_index: -1,
                        sound_id,
                    });
            }
            return step.live;
        }
        let auxiliary_membership = live
            .arena
            .objects
            .castle_auxiliary_membership(&live.arena.entities);
        if let Some(result) = live
            .arena
            .step_castle_build_source(
                source_slot,
                &mut live.terrain,
                Some(area_damage::ActorDomains::new(
                    &mut live.goats,
                    &mut live.ordinary,
                )),
            )
            .expect("actual Castle BUILD callback")
        {
            return result;
        }
        live.arena.objects.step_castle_child_terminal_slot(
            source_slot,
            &mut live.arena.entities,
            &auxiliary_membership,
            &mut live.terrain,
        )
    }
}

pub(crate) struct CampaignSpellTestView<'a> {
    session: &'a mut Mc2Simulation,
}

impl std::ops::Deref for CampaignSpellTestView<'_> {
    type Target = CampaignSpellState;

    fn deref(&self) -> &Self::Target {
        &self.session.shared_spells
    }
}

impl std::ops::DerefMut for CampaignSpellTestView<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session.shared_spells
    }
}

impl CampaignSpellTestView<'_> {
    fn with_terrain<R>(
        &mut self,
        callback: impl FnOnce(&mut CampaignSpellState, &SessionTerrain) -> R,
    ) -> R {
        let live = &mut self.session.session.state.live;
        callback(&mut live.shared_spells, &live.terrain)
    }

    pub(crate) fn reset(self) {
        self.session.reset();
    }

    pub(crate) fn step_speed_pickup(
        &mut self,
        player_entity_index: u16,
        player_position: Position,
    ) -> Result<SpeedPickupStep> {
        self.with_terrain(|shared, terrain| {
            shared.step_speed_pickup(player_entity_index, player_position, terrain)
        })
    }

    pub(crate) fn step_shared_pickup(
        &mut self,
        source_slot: u16,
        player_entity_index: u16,
        player_position: Position,
    ) -> Result<Option<SpeedPickupStep>> {
        self.with_terrain(|shared, terrain| {
            shared.step_shared_pickup(source_slot, player_entity_index, player_position, terrain)
        })
    }

    pub(crate) fn step_spell_acquisition(
        &mut self,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        self.with_terrain(|shared, terrain| {
            shared.step_spell_acquisition(
                family,
                player_entity_index,
                player_position,
                terrain,
            )
        })
    }

    pub(crate) fn step_spell_acquisition_with_economy(
        &mut self,
        economy: &mut WorldObjectState,
        family: u8,
        player_entity_index: u16,
        player_position: Position,
    ) -> Result<Option<SpellHolderAcquisitionOutcome>> {
        self.with_terrain(|shared, terrain| {
            shared.step_spell_acquisition_with_economy(
                economy,
                family,
                player_entity_index,
                player_position,
                terrain,
            )
        })
    }
}

pub(crate) struct SettlementTestView<'a> {
    session: &'a mut Mc2Simulation,
}

impl std::ops::Deref for SettlementTestView<'_> {
    type Target = SettlementState;

    fn deref(&self) -> &Self::Target {
        &self.session.ordinary
    }
}

impl std::ops::DerefMut for SettlementTestView<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.session.ordinary
    }
}

impl SettlementTestView<'_> {
    fn with_terrain<R>(
        &mut self,
        callback: impl FnOnce(&mut SettlementState, &SessionTerrain) -> R,
    ) -> R {
        let live = &mut self.session.session.state.live;
        callback(&mut live.ordinary, &live.terrain)
    }

    pub(crate) fn reset(self) {
        self.session.reset();
    }

    pub(crate) fn step_house_action_52(&mut self, source_slot: u16) -> Vec<HouseStepEvent> {
        self.with_terrain(|ordinary, terrain| ordinary.step_house_action_52(source_slot, terrain))
    }

    pub(crate) fn step_villager_action_105(&mut self, source_slot: u16) -> Vec<VillagerStepEffect> {
        self.with_terrain(|ordinary, terrain| {
            ordinary.step_villager_action_105(source_slot, terrain)
        })
    }

    pub(crate) fn step_dolmen_action_6(&mut self, source_slot: u16) -> Result<DolmenStep> {
        self.with_terrain(|ordinary, terrain| ordinary.step_dolmen_action_6(source_slot, terrain))
    }
}

impl Mc2Simulation {
    pub(crate) fn cf10_probe_invalid_selector_cleanup(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        self.hide_invalid_selector(source_slot)
    }

    pub(crate) fn cf10_production_schedule_receipts(
        &self,
    ) -> Vec<ScheduleReceipt<ResolvedSourcePlan>> {
        CF10_PRODUCTION_SCHEDULE_RECEIPTS.with(|receipts| receipts.borrow().clone())
    }

    pub(crate) fn take_model9_conversion_receipts(&self) -> Vec<Model9ConversionReceipt> {
        MODEL9_CONVERSION_RECEIPTS.with(|receipts| std::mem::take(&mut *receipts.borrow_mut()))
    }

    pub(crate) fn start_model9_callback_trace(&self, target: SourceEntityHandle) {
        MODEL9_CALLBACK_TRACE.with(|trace| *trace.borrow_mut() = Some((target, Vec::new())));
    }

    pub(crate) fn take_model9_callback_trace(&self) -> Vec<Model9CallbackReceipt> {
        MODEL9_CALLBACK_TRACE.with(|trace| {
            trace
                .borrow_mut()
                .take()
                .map_or_else(Vec::new, |(_, receipts)| receipts)
        })
    }

    pub(crate) fn take_archer_child_damage_receipts(&self) -> Vec<ArcherChildDamageReceipt> {
        ARCHER_CHILD_DAMAGE_RECEIPTS.with(|receipts| std::mem::take(&mut *receipts.borrow_mut()))
    }

    pub(crate) fn start_firefly_attack_trace(&self) {
        FIREFLY_ATTACK_TRACE
            .with(|trace| *trace.borrow_mut() = Some(FireflyAttackTrace::default()));
    }

    pub(crate) fn take_firefly_attack_trace(&self) -> FireflyAttackTrace {
        FIREFLY_ATTACK_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
    }

    pub(crate) fn start_creature17_trace(&self) {
        CREATURE17_TRACE.with(|trace| *trace.borrow_mut() = Some(Creature17Trace::default()));
    }

    pub(crate) fn watch_dolmen_terrain_for_test(&self, dolmen: SourceEntityHandle) {
        CREATURE17_TRACE.with(|trace| {
            if let Some(trace) = trace.borrow_mut().as_mut() {
                trace.dolmen_terrain_watch = Some(dolmen);
            }
        });
    }

    pub(crate) fn take_creature17_trace(&self) -> Creature17Trace {
        CREATURE17_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
    }

    pub(crate) fn start_transport_audio_trace(&self) {
        TRANSPORT_AUDIO_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
    }

    pub(crate) fn take_transport_audio_trace(&self) -> Vec<TransportAudioBoundaryReceipt> {
        TRANSPORT_AUDIO_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
    }

    pub(crate) fn cf10_set_model22_child_action(&mut self, source_slot: u16, action: u8) -> bool {
        let Some(child) = self
            .session
            .state
            .live
            .arena
            .objects
            .fields
            .model22_spawned_children
            .iter_mut()
            .find(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        child.action = action;
        true
    }

    pub(crate) fn cf10_first_model22_child_slot(&self) -> Option<u16> {
        self.session
            .state
            .live
            .arena
            .objects
            .fields
            .model22_spawned_children
            .iter()
            .find(|child| child.active)
            .map(|child| child.source_entity_index)
    }

    pub(crate) fn cf07_rng_observation(&self) -> (u32, u32, u32, u16, Box<[(u16, u16)]>) {
        let effect_rng = self
            .session
            .state
            .live
            .core
            .context
            .effects
            .as_ref()
            .map_or(0, |effects| effects.global_rng);
        let entity_streams = self
            .session
            .state
            .live
            .arena
            .entities
            .iter()
            .map(|entity| (entity.index, entity.entity_rng))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        (
            self.session.state.live.arena.global_rng,
            self.session.state.live.core.runtime.random_state,
            effect_rng,
            self.canonical_terrain().terrain_rng(),
            entity_streams,
        )
    }

    /// Read the two mutable Type_str_164 orientation words needed by the
    /// Nyphur spell constructors.  The Level 2 player row is the lossless
    /// owner of these words; the common-upkeep carrier owns the separately
    /// ticking byte_0x154 value.  A truncated or non-Level-2 carrier is a
    /// closed producer admission failure.
    pub(super) fn rival_wizard_type_str_orientation(&self) -> Option<(i16, i16)> {
        self.rival_type_str_orientation(LEVEL2_NYPHUR_ENTITY_INDEX)
    }

    pub(crate) fn configured_source_bindings_for_test(
        &self,
        level: crate::level_definition::LevelDefinition,
    ) -> SemanticLevelBindings {
        self.session
            .definition
            .configured_source_bindings_for_test(level)
    }

    pub(crate) fn replace_rival_wizard_binding_for_test(
        &mut self,
        id: sim_definition::level_definition::RivalWizardId,
        entity_index: u16,
    ) {
        let mut definition = (*self.session.definition).clone();
        definition.replace_rival_wizard_binding_for_test(id, entity_index);
        self.session.definition = Arc::new(definition);
    }

    pub(crate) fn creature_kind_for_source_slot(&self, source_slot: u16) -> Option<CreatureKind> {
        self.creature_identity_for_source_slot(source_slot)
            .map(|identity| identity.kind)
    }

    pub(crate) fn creature_runtime_census(
        &self,
    ) -> crate::campaign::source_arena::CreatureRuntimeCensus {
        self.session.state.live.arena.creature_runtime_census(
            self.session.definition.initial_creature_bindings(),
            self.session.definition.authored_creature_bindings(),
        )
    }

    pub(crate) fn changing_source_animation_demands(
        &self,
        demands: &[u16],
    ) -> std::result::Result<Vec<u16>, String> {
        let mut animations = self.session.state.live.source_animations.clone();
        let mut changed = Vec::new();
        for &selector in demands {
            if animations.demand(selector)? {
                changed.push(selector);
            }
        }
        Ok(changed)
    }

    pub(crate) fn canonical_player_life_for_test(&self) -> i32 {
        self.session.state.live.player_life
    }

    pub(crate) fn player_life_regen_for_test(&self) -> i32 {
        self.session
            .state
            .live
            .shared_spells
            .player_life_regen_for_test()
    }

    /// Stage one real package activation-group boundary for a focused
    /// downstream production test. Constructors, allocator behavior, source
    /// ordering, callbacks, epilogues, and cleanup remain owned by the normal
    /// shared engine path.
    pub(crate) fn activate_authored_group_prerequisite_for_test(
        &mut self,
        target_group: u16,
    ) -> std::result::Result<(), String> {
        self.consume_authored_group(0, 0, target_group)
    }

    /// Stage one already-arrived Fireball pulse at a real imported Skeleton.
    /// The ordinary model-9 callback still owns mailbox consumption, damage
    /// branching, epilogue, death outputs, and later reclaim.
    pub(crate) fn stage_imported_skeleton_fireball_damage_for_test(
        &mut self,
        source_slot: u16,
        owner_entity_index: u16,
        damage: u16,
    ) -> std::result::Result<(), String> {
        let position = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.index == source_slot
                    && source.class == 5
                    && source.model == 9
            })
            .map(|source| source.position)
            .ok_or_else(|| format!("source slot {source_slot} is not a live imported Skeleton"))?;
        self.apply_class10_model0_damage(economy::damage::Class10Model0Step {
            live: true,
            first_impact: true,
            damage_pulse: true,
            owner_entity_index,
            payload: damage,
            position,
        });
        let source = &self.session.state.live.arena.entities[usize::from(source_slot)];
        if source.source_upkeep_word_62() != owner_entity_index
            || source.source_upkeep_payload() != i32::from(damage)
        {
            return Err(format!(
                "Skeleton source slot {source_slot} did not receive the Fireball damage mailbox"
            ));
        }
        Ok(())
    }

    /// Stage only the qualified Level-1 objective boundary immediately before
    /// the final Firefly-absence predicate. Production creature callbacks,
    /// objective evaluation, the reset-live level-end gate, and group 4 remain
    /// owned by the ordinary scheduler.
    pub(crate) fn stage_level_one_final_objective_prerequisite_for_test(
        &mut self,
    ) -> std::result::Result<(), String> {
        const FINAL_STAGE: usize = 4;
        let objective_id =
            crate::level_definition::LevelObjectiveId::parse("objective.clear.lethal_fireflies")
                .map_err(|error| error.to_string())?;
        let semantic = self
            .session
            .definition
            .semantic_level()
            .and_then(|level| level.objectives().get(FINAL_STAGE))
            .ok_or_else(|| "qualified Level-1 final objective is missing".to_owned())?;
        if semantic.id() != &objective_id
            || semantic.condition() != ObjectiveCondition::NoLivingCreatures(CreatureKind::Firefly)
        {
            return Err("qualified Level-1 final objective is not Firefly absence".to_owned());
        }
        let stage_count = self.session.state.live.core.runtime.objectives[0]
            .stage_selectors
            .len();
        for stage_index in 0..stage_count {
            let state = if stage_index < FINAL_STAGE { 2 } else { 0 };
            self.session
                .state
                .live
                .core
                .runtime
                .set_objective_stage_selector_for(0, stage_index, state);
        }
        self.session
            .state
            .live
            .core
            .runtime
            .set_objective_stage_selector_for(0, FINAL_STAGE, 1);
        self.session
            .state
            .live
            .core
            .runtime
            .set_objective_text_selector_for(0, FINAL_STAGE);
        self.session
            .state
            .live
            .core
            .runtime
            .set_objective_level_end_for(0, 0);
        while self.session.state.live.core.runtime.objectives[0].done != 0 {
            self.session
                .state
                .live
                .core
                .runtime
                .consume_objective_done_pause_for(0);
        }
        self.session.state.live.objective_pause = 0;
        self.session.state.live.objective_done = false;
        Ok(())
    }

    /// Declare only local player funding and capacity for focused gameplay
    /// checks. No objective, NPC, RNG or lifetime state is changed.
    pub(crate) fn stage_player_mana_for_test(
        &mut self,
        mana: i32,
    ) -> std::result::Result<(), String> {
        if mana < 0 {
            return Err("player mana prerequisite must be nonnegative".into());
        }
        let live = &mut self.session.state.live;
        let player = live.core.state.entity_index;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, mana);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        live.shared_spells.set_local_player_mana_for_test(mana);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_mana(mana);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        parent.set_mana_regen(0);
        let parent = parent.clone();
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = mana;
        }
        Ok(())
    }

    /// Declared player progression/resources for the focused guardian
    /// encounter. No creature, health, RNG, phase or lifetime is changed.
    pub(crate) fn stage_level_three_guardian_prerequisites_for_test(
        &mut self,
        mana: i32,
    ) -> std::result::Result<(), String> {
        if mana < 0
            || !self
                .session
                .definition
                .semantic_level()
                .and_then(|level| level.objectives().get(1))
                .is_some_and(|objective| {
                    objective.id().as_str() == "objective.clear.guardian_dragons"
                        && objective.condition()
                            == ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon)
                })
        {
            return Err("guardian prerequisite requires the actual Level3 Dragon objective".into());
        }
        let live = &mut self.session.state.live;
        live.core
            .runtime
            .set_objective_stage_selector_for(0, 0, 2);
        live.core
            .runtime
            .set_objective_stage_selector_for(0, 1, 1);
        live.core
            .runtime
            .set_objective_text_selector_for(0, 1);
        let player = live.core.state.entity_index;
        live.arena
            .objects
            .owner_base_max_mana
            .insert(player, mana);
        live.arena
            .objects
            .rebuild_source_owner_max_mana_projection();
        let capacity = live.arena.objects.owner_max_mana_capacity(player);
        live.shared_spells.set_local_player_mana_for_test(mana);
        let parent = &mut live.arena.entities[usize::from(player)];
        parent.set_mana(mana);
        parent.max_mana = capacity;
        parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
        let parent = parent.clone();
        live.shared_spells
            .sync_player_entity_from_authority(&parent);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        if let Some(fire) = live.core.context.spell_fire.as_mut() {
            fire.caster.mana = mana;
        }
        Ok(())
    }

    /// Stage only the four earlier objectives for the focused Level-3 final
    /// Bee combat gate. The final absence predicate and its following-pass
    /// exit-group producer remain ordinary scheduler consumers.
    pub(crate) fn stage_level_three_final_bee_objective_prerequisite_for_test(
        &mut self,
    ) -> std::result::Result<(), String> {
        const FINAL_STAGE: usize = 4;
        let objective_id =
            crate::level_definition::LevelObjectiveId::parse("objective.clear.final_bees")
                .map_err(|error| error.to_string())?;
        let semantic = self
            .session
            .definition
            .semantic_level()
            .and_then(|level| level.objectives().get(FINAL_STAGE))
            .ok_or_else(|| "qualified Level-3 final objective is missing".to_owned())?;
        if semantic.id() != &objective_id
            || semantic.condition() != ObjectiveCondition::NoLivingCreatures(CreatureKind::Bee)
        {
            return Err("qualified Level-3 final objective is not Bee absence".to_owned());
        }
        let runtime = &mut self.session.state.live.core.runtime;
        for stage_index in 0..runtime.objectives[0].stage_selectors.len() {
            let state = if stage_index < FINAL_STAGE { 2 } else { 0 };
            runtime.set_objective_stage_selector_for(0, stage_index, state);
        }
        runtime.set_objective_stage_selector_for(0, FINAL_STAGE, 1);
        runtime.set_objective_text_selector_for(0, FINAL_STAGE);
        runtime.set_objective_level_end_for(0, 0);
        while runtime.objectives[0].done != 0 {
            runtime.consume_objective_done_pause_for(0);
        }
        self.session.state.live.objective_pause = 0;
        self.session.state.live.objective_done = false;
        Ok(())
    }

    /// Corrupt only the private terminal result byte after a completed exit,
    /// so the neutral completion projection's fail-closed branch can be
    /// discriminated without exposing that source byte in production APIs.
    pub(crate) fn corrupt_completed_exit_result_for_test(&mut self, result_code: u8) {
        assert!(self.session.state.live.level_exit.complete);
        self.session.state.live.level_exit.result_code = result_code;
    }

    /// Hide the five real Level-3 stage Worm roots so the package-present
    /// imported absence countdown can be exercised through its ordinary
    /// scheduler path. The source rows and countdown carrier remain otherwise
    /// untouched.
    pub(crate) fn hide_imported_stage_worm_roots_for_test(&mut self) -> usize {
        let mut hidden = 0;
        for source in &mut self.session.state.live.arena.entities {
            if source.active && source.class == 5 && source.model == 3 && source.action == 31 {
                source.disable_drawing();
                hidden += 1;
            }
        }
        hidden
    }

    /// Stage source mailbox damage on the five real imported Level-3 Worm
    /// roots. Their action-31 callbacks, action-28/29 death tail, epilogues,
    /// and following-pass reclaim remain production-owned.
    pub(crate) fn stage_imported_worm_root_mailbox_for_test(
        &mut self,
        source_slot: u16,
        attacker_slot: u16,
        lethal: bool,
    ) -> bool {
        let Some(source) = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(source_slot))
            .filter(|source| {
                source.active
                    && source.class == 5
                    && source.model == 3
                    && matches!(source.action, 25..=31)
            })
        else {
            return false;
        };
        let damage = if lethal {
            source.life.saturating_add(1)
        } else {
            1
        };
        source.record[98..102].copy_from_slice(&damage.to_le_bytes());
        source.record[102..104].copy_from_slice(&attacker_slot.to_le_bytes());
        true
    }

    /// Stage one real imported Worm body mailbox. The ordinary action-232
    /// callback still owns predecessor following, damage consumption, map
    /// synchronization, and its scheduler epilogue.
    pub(crate) fn stage_imported_worm_child_mailbox_for_test(
        &mut self,
        root_slot: u16,
        child_ordinal: u16,
        attacker_slot: u16,
        damage: i32,
    ) -> Option<u16> {
        let child_slot = root_slot.checked_add(child_ordinal)?.checked_add(1)?;
        let child = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(child_slot))
            .filter(|child| {
                child.active
                    && child.class == 5
                    && child.model == 3
                    && child.action == 232
                    && child.source_id == root_slot
            })?;
        child.record[98..102].copy_from_slice(&damage.to_le_bytes());
        child.record[102..104].copy_from_slice(&attacker_slot.to_le_bytes());
        Some(child_slot)
    }

    /// Put an imported action-26 Worm on its real cadence next to the bound
    /// target. The callback still owns the Fireball transaction and epilogue.
    pub(crate) fn stage_imported_worm_attack_cadence_for_test(
        &mut self,
        source_slot: u16,
        target_slot: u16,
    ) -> bool {
        let Some(target) = self
            .session
            .state
            .live
            .arena
            .entities
            .get(usize::from(target_slot))
            .filter(|target| target.active && target.life >= 0)
            .cloned()
        else {
            return false;
        };
        let Some(source) = self
            .session
            .state
            .live
            .arena
            .entities
            .get_mut(usize::from(source_slot))
            .filter(|source| {
                source.active && source.class == 5 && source.model == 3 && source.action == 26
            })
        else {
            return false;
        };
        source.set_phase(30);
        source.position = target.position;
        source.position.x = source.position.x.wrapping_sub(0x0100);
        source.record[154..156].copy_from_slice(&target_slot.to_le_bytes());
        true
    }

    pub(crate) fn stage_no_castle_retry_for_test(&mut self) {
        self.session
            .state
            .live
            .source_player_result
            .record_single_player_no_castle_recovery();
    }

    /// Keep the already-proven incoming-combat player carrier coherent while
    /// a focused campaign test positions and aims a real cast. Gameplay still
    /// constructs and schedules the spell, flyer, impact, and damage normally.
    pub(crate) fn set_level2_player_aim_for_test(&mut self, yaw: i16, pitch: i16) {
        let auxiliary = self
            .session
            .state
            .live
            .shared_spells
            .beyond_sight_auxiliary();
        let player_yaw = yaw.wrapping_sub(auxiliary.next_entity) & 0x07ff;
        let player_pitch = pitch.wrapping_sub(auxiliary.entity_index2) & 0x07ff;
        let player_slot = self.session.state.live.core.state.entity_index;
        let player = &mut self.session.state.live.arena.entities[usize::from(player_slot)];
        player.set_yaw(player_yaw);
        player.set_pitch(player_pitch);
        player.set_control_flags(player.control_flags | 0x800);
        let snapshot = player.clone();
        let state = &mut self.session.state.live.core.state;
        state.yaw = player_yaw;
        state.display_pitch = player_pitch;
        state.effective_pitch = player_pitch;
        state.pitch_accumulator = player_pitch;
        state.roll_accumulator = 0;
        state.skip_flight_once = true;
        self.session
            .state
            .live
            .shared_spells
            .sync_player_entity_from_authority(&snapshot);
    }

    #[must_use]
    pub(crate) fn fixture_shared_spells_mut(&mut self) -> CampaignSpellTestView<'_> {
        CampaignSpellTestView { session: self }
    }

    pub(crate) fn castle_projectile_site_admitted_for_test(&self, position: Position) -> bool {
        let live = &self.session.state.live;
        !live.arena.objects.castle_projectile_site_blocked(
            position,
            &live.arena.entities,
            &live.terrain,
        )
    }

    #[must_use]
    pub(crate) fn fixture_world_objects_mut(&mut self) -> WorldObjectTestView<'_> {
        WorldObjectTestView { session: self }
    }

    #[must_use]
    pub(crate) fn fixture_ordinary_mut(&mut self) -> SettlementTestView<'_> {
        SettlementTestView { session: self }
    }

    /// Predict one current-source acquisition on cloned carriers only. This
    /// does not spend mana, advance the live world, or prove the later shot.
    /// The real source pass may change a target before the actual cast.
    pub(crate) fn possession_target_prediction_for_test(
        &self,
        origin: Position,
        yaw: i16,
        pitch: i16,
    ) -> std::result::Result<
        Option<(
            crate::campaign::source_arena::SourceEntityHandle,
            source_target::View,
            Position,
        )>,
        String,
    > {
        let mut prediction = self.clone();
        let player = prediction.session.state.live.core.state.entity_index;
        prediction
            .set_entity_position(player, origin)
            .map_err(|error| error.to_string())?;
        prediction.set_level2_player_aim_for_test(yaw, pitch);
        prediction.session.state.live.core.state.actual_speed = 0;
        prediction.session.state.live.core.state.target_speed = 0;
        let live = &prediction.session.state.live;
        let holder_slot = live.shared_spells.local_player().enabled_spell_holders[1];
        let holder = live
            .shared_spells
            .pickup(holder_slot)
            .cloned()
            .ok_or_else(|| "Possession prediction requires the current holder".to_owned())?;
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let parent = source_target::status_parent(
            &live.arena,
            context,
            holder.source_spell_parent_entity_index(),
        )?
        .ok_or_else(|| "Possession prediction requires the current parent".to_owned())?;
        let tier = crate::spell_activation::applied_spell_tier(holder.level_gate)
            .filter(|tier| *tier < 3)
            .ok_or_else(|| "Possession prediction requires a source cast tier".to_owned())?;
        let properties = prediction.session.definition.possession_properties;
        let slot = prediction
            .spawn_possession_from_holder(
                &holder,
                &parent,
                properties.tiers[usize::from(tier)].source_life,
                properties,
            )
            .ok_or_else(|| "Possession prediction failed ordinary flyer allocation".to_owned())?;
        let live = &mut prediction.session.state.live;
        // SourceSlotChain capture rewrites next words. It must operate on
        // the cloned arena and cloned external actor owners, never on self.
        let lists = area_damage::capture_effect_lists(
            &mut live.arena,
            Some(area_damage::ActorDomains::new(
                &mut live.goats,
                &mut live.ordinary,
            )),
        );
        live.arena.rebuild_possession_guidance_source_slots();
        let context = source_target::Context {
            spells: Some(&live.shared_spells),
            collision_shapes: prediction.session.definition.collision_shapes(),
            map_type: Some(live.terrain.map_type()),
            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
        };
        let frame = source_target::possession_collision_frame(
            &live.arena,
            context,
            slot,
            &live.terrain,
            Some(&lists),
        )?;
        let moved = live
            .arena
            .possession_projectile_moved(
                slot,
                &live.terrain,
                live.ordinary.houses(),
                lists.model45_slots(&live.arena),
                &live.arena.entities,
                Some(frame.guidance),
                Some(&frame.acquisition_candidates),
            )
            .ok_or_else(|| "Possession prediction lost its constructed flyer".to_owned())?;
        let target = moved.target_source_entity_index;
        if target == 0 {
            return Ok(None);
        }
        let handle = live
            .arena
            .handle(target)
            .ok_or_else(|| "Possession prediction selected a noncurrent target".to_owned())?;
        let view = source_target::read(&live.arena, context, target)?
            .ok_or_else(|| "Possession prediction selected an unreadable target".to_owned())?;
        let top = Position {
            z: view.position.z.wrapping_add(if view.model == 2 {
                0
            } else {
                view.collision.map_or(0, |shape| shape.vertical_offset)
            }),
            ..view.position
        };
        Ok(Some((handle, view, top)))
    }

    pub(crate) fn possession_guidance_target_top_for_test(
        &self,
        source_slot: u16,
    ) -> Option<Position> {
        self.session
            .state
            .live
            .arena
            .objects
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == source_slot)
            .map(possession_guidance_target_top)
    }

    pub(super) fn model9_dynamic_damage_targets(
        &self,
    ) -> Vec<campaign_shared_families::Model9DamageTarget> {
        let economy = &self.session.state.live.arena.objects;
        let mut targets = economy
            .authored_class5()
            .iter()
            .filter(|row| row.active)
            .map(|row| campaign_shared_families::Model9DamageTarget {
                source_slot: row.source_entity_index,
                source_id: row.source_entity_index,
                class: 5,
                model: row.model,
            })
            .collect::<Vec<_>>();
        targets.extend(
            economy
                .authored_dragon_parts()
                .iter()
                .filter(|row| row.active)
                .map(|row| campaign_shared_families::Model9DamageTarget {
                    source_slot: row.source_entity_index,
                    source_id: row.entity_id,
                    class: 5,
                    model: row.model,
                }),
        );
        targets.extend(
            economy
                .bee_creatures()
                .iter()
                .filter(|row| row.active)
                .map(|row| campaign_shared_families::Model9DamageTarget {
                    source_slot: row.source_entity_index,
                    source_id: row.entity_id,
                    class: row.source_class,
                    model: row.model,
                }),
        );
        for castle in economy.live_castles() {
            targets.push(campaign_shared_families::Model9DamageTarget {
                source_slot: castle.source_entity_index,
                source_id: castle.source_id_entity_index,
                class: 3,
                model: 2,
            });
        }
        targets.extend(
            economy
                .house_residents()
                .iter()
                .filter(|row| row.active)
                .map(|row| campaign_shared_families::Model9DamageTarget {
                    source_slot: row.source_entity_index,
                    source_id: row.source_id,
                    class: 5,
                    model: row.model,
                }),
        );
        targets
    }

    pub(super) fn step_imported_model9_inner_20940(
        &mut self,
        source_slot: u16,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
    ) -> std::result::Result<(), String> {
        let movement_pose =
            self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.movement_particle))?;
        let reaction_pose =
            self.model9_particle_pose(usize::from(MC2_SKELETON_ASSETS.reaction_particle))?;
        let (scan_period, awareness_radius, scanned_model) = {
            let live = &self.session.state.live;
            let source = &live.arena.entities[usize::from(source_slot)];
            let parameter_index = source.parameter_relation.ok_or_else(|| {
                format!("model-9 source slot {source_slot} has no descriptor relation")
            })?;
            let parameter = self
                .session
                .definition
                .presentation
                .entity_parameters
                .get(usize::from(parameter_index))
                .ok_or_else(|| {
                    format!(
                        "model-9 source slot {source_slot} descriptor {parameter_index} is out of bounds"
                    )
                })?;
            let scan_period = u16::from_le_bytes([parameter[26], parameter[27]]);
            if scan_period == 0 {
                return Err(format!(
                    "model-9 source slot {source_slot} descriptor scan period is zero"
                ));
            }
            let awareness_radius = i32::from(i16::from_le_bytes([parameter[28], parameter[29]]));
            let scanned_model =
                [4_u8, 12, 13][usize::from((u16::from(source.phase) / scan_period) % 3)];
            (scan_period, awareness_radius, scanned_model)
        };
        let candidates = pass_start_class5_model_slots[usize::from(scanned_model)]
            .iter()
            .copied()
            .filter_map(|candidate_slot| {
                self.session
                    .state
                    .live
                    .arena
                    .class5_position(candidate_slot)
                    .map(
                        |position| campaign_shared_families::Model9ReactionCandidate {
                            source_slot: candidate_slot,
                            position,
                        },
                    )
            })
            .collect::<Vec<_>>();
        let (position, source, outcome) = {
            let live = &self.session.state.live;
            // Only this row changes during the kernel. Borrow the original
            // table as the frozen callback view, including its old source row.
            let mut source = live.arena.entities[usize::from(source_slot)].clone();
            let outcome = campaign_shared_families::step_model9_inner_20940(
                &mut source,
                &live.terrain,
                &live.arena.entities,
                |slot| {
                    Self::model9_current_damage_target(
                        &live.arena,
                        source_target::Context {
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
                            collision_shapes: self.session.definition.collision_shapes(),
                            ..source_target::Context::from_ordinary(&live.goats, &live.ordinary)
                        },
                        slot,
                    )
                },
                movement_pose,
                reaction_pose,
                scan_period,
                awareness_radius,
                &candidates,
            );
            let position = source.position;
            // Damage consumption can mutate the row before a child/attacker
            // error. Preserve those writes before propagating the result.
            (position, source, outcome)
        };
        self.session.state.live.arena.entities[usize::from(source_slot)] = source;
        let outcome = outcome.map_err(|error| error.to_string())?;
        if let Some(prey_slot) = outcome.prey_to_consume {
            self.convert_model9_prey(source_slot, prey_slot, scan_period, true)?;
        }
        self.session
            .state
            .live
            .arena
            .objects
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .map_err(|error| {
                format!("model-9 source slot {source_slot} map sync failed: {error}")
            })?;
        Ok(())
    }

    /// Feed one already-produced class-10/model-0 callback result through the
    /// real overlap/mailbox adapter. The distinct class-9 -> class-10 numeric
    /// lifecycle is covered separately; this seam keeps the Level-1 package
    /// test focused on the Firefly target and death consumer.
    pub(crate) fn fireball_impact_goat_overlap_slots_for_test(
        &self,
        position: Position,
        owner_entity_index: u16,
        payload: u16,
    ) -> Vec<u16> {
        self.class10_model0_goat_overlap_slots(
            economy::damage::Class10Model0Step {
                live: true,
                first_impact: true,
                damage_pulse: true,
                owner_entity_index,
                payload,
                position,
            },
        )
    }

    pub(crate) fn apply_fireball_impact_to_firefly_for_test(
        &mut self,
        position: Position,
        owner_entity_index: u16,
        payload: u16,
    ) {
        self.apply_class10_model0_damage(economy::damage::Class10Model0Step {
            live: true,
            first_impact: true,
            damage_pulse: true,
            owner_entity_index,
            payload,
            position,
        });
    }

    pub(crate) fn replay_legacy_switch_occupancy_for_test(&self) -> bool {
        self.session.replay_policy.legacy_switch_occupancy
    }

    /// Control the player's health and deliver a source contact for a
    /// connected death/retry check; ordinary scheduling consumes the hit.
    pub(crate) fn stage_lethal_player_contact_for_test(&mut self, attacker: u16) {
        let live = &mut self.session.state.live;
        let player = live.core.state.entity_index;
        live.player_protection_ticks = 0;
        live.player_life = 10;
        live.arena.entities[usize::from(player)].set_life(10);
        live.shared_spells.set_player_entity_life(10);
        live.shared_spells
            .sync_typed_spell_parent_caches_from_player_entity();
        self.queue_player_contact_damage(200, attacker);
    }

    pub(crate) fn queue_player_contact_damage_for_test(
        &mut self,
        damage: i32,
        attacker: u16,
    ) {
        self.queue_player_contact_damage(damage, attacker);
    }

    pub(crate) fn step_level2_source_pass(&mut self, pass: u8) {
        let mut evidence = Vec::new();
        self.step_source_pass_with_player(
            pass,
            crate::LatchedCommand::default(),
            crate::FlightTuning::CLASSIC,
            &mut evidence,
        )
        .map(|_| ())
        .expect("test source pass has only admitted selectors");
    }
}
