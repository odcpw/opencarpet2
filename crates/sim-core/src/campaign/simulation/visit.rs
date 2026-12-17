use crate::campaign::dispatch::ExistingHandler;
use crate::native_world::{ArenaCursorRow, ArenaObjectKind, Mc2DispatchEvent, cave_spells};

use super::super::{ResolvedSourceVisit, SourceRoute, update_key};

use super::CampaignSourceScheduler;

impl CampaignSourceScheduler<'_, '_> {
    pub(super) fn dispatch_source_visit(
        &mut self,
        source_slot: u16,
        visit: &ResolvedSourceVisit,
    ) -> std::result::Result<(), String> {
        if self.owner.visit_morph_body_source_slot(source_slot)? {
            return Ok(());
        }
        // A recycled address can retain a raw Morph holder until its new
        // pickup runs. Dispatch the holder only for the current action.
        if visit.key == update_key(15, 12)
            && self.owner.visit_morph_holder_source_slot(source_slot)?
        {
            return Ok(());
        }
        match (visit.handler, visit.route) {
            (ExistingHandler::FinalBoss, SourceRoute::Imported) => self.owner.visit_final_boss(
                self.pass,
                source_slot,
                self.player_entity_index,
                &mut self.player_position,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class9_slots,
                &self.effect_lists,
            )?,
            (ExistingHandler::Creature27, SourceRoute::Imported) => self.owner.visit_creature27(
                self.pass,
                source_slot,
                self.player_entity_index,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
            )?,
            (ExistingHandler::Creature22, SourceRoute::Imported) => self.owner.visit_creature22(
                self.pass,
                source_slot,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
            )?,
            (
                ExistingHandler::Creature24
                | ExistingHandler::Spider
                | ExistingHandler::Wyvern
                | ExistingHandler::Creature17
                | ExistingHandler::Creature18
                | ExistingHandler::Creature21
                | ExistingHandler::Creature23
                | ExistingHandler::Creature26
                | ExistingHandler::Creature28
                | ExistingHandler::Cymmerian,
                SourceRoute::Imported,
            ) => self.owner.visit_imported_creature(
                self.pass,
                source_slot,
                visit,
                self.player_entity_index,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
            )?,
            (
                ExistingHandler::MeteorProjectile
                | ExistingHandler::LightningProjectile
                | ExistingHandler::DisasterSpellProjectile
                | ExistingHandler::FieldSpellProjectile
                | ExistingHandler::DirectionalSpellProjectile
                | ExistingHandler::MagicMineProjectile
                | ExistingHandler::AllianceProjectile
                | ExistingHandler::Creature17Projectile
                | ExistingHandler::SummonArmyProjectile,
                SourceRoute::Imported,
            ) => self.owner.visit_spell_projectile(
                self.pass,
                source_slot,
                visit,
                self.player_entity_index,
                &mut self.player_position,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
                &self.pass_start_capture_slots,
            )?,
            (ExistingHandler::SpiderWeb, SourceRoute::Imported) => {
                self.owner.visit_spider_web(self.pass, source_slot)?
            }
            (ExistingHandler::Mushrooms, SourceRoute::Imported) => {
                let live = &mut self.owner.session.state.live;
                crate::world::scenery::mushrooms::step_slot(
                    &mut live.arena,
                    &mut live.terrain,
                    source_slot,
                    &self.owner.session.definition.presentation.particles,
                )?;
            }
            (ExistingHandler::Fields, SourceRoute::Imported) => self.owner.visit_imported_field(
                self.pass,
                source_slot,
                visit,
                self.player_entity_index,
                &mut self.player_position,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
            )?,
            (ExistingHandler::TerrainDisasters, SourceRoute::Imported) => {
                self.owner.visit_terrain_disaster(
                    source_slot,
                    self.player_entity_index,
                    &mut self.player_position,
                    &self.effect_lists,
                )?
            }
            (ExistingHandler::CaveSpell, SourceRoute::Imported) => {
                let live = &mut self.owner.session.state.live;
                let current_class3_slots = self.effect_lists.current_class3_slots(&live.arena);
                cave_spells::step_source(
                    &mut live.arena,
                    &mut live.terrain,
                    &mut live.shared_spells,
                    &mut live.core,
                    source_slot,
                    &self.owner.session.definition.presentation.entity_parameters,
                    &current_class3_slots,
                )?;
            }
            (ExistingHandler::CaveFeatures, SourceRoute::Imported) => {
                self.owner.visit_cave_feature(source_slot)?;
            }
            (ExistingHandler::Class14Events, SourceRoute::Imported) => {
                self.owner.visit_imported_item(source_slot)?;
            }
            (ExistingHandler::BallisticScenery, SourceRoute::Imported) => {
                self.owner.step_imported_ballistic_scenery(source_slot)?;
            }
            (ExistingHandler::StaticScenery, SourceRoute::Imported) => {
                crate::world::scenery::static_objects::step(
                    &self.owner.session.state.live.arena,
                    source_slot,
                )?;
            }
            (
                ExistingHandler::CountdownSwitch
                | ExistingHandler::SwitchProducers
                | ExistingHandler::ObjectiveSwitch,
                SourceRoute::Imported
                | SourceRoute::ExitSwitch
                | SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredSwitchProducer,
                    ..
                }),
            ) => {
                self.owner.step_activation_switch(
                    self.pass,
                    source_slot,
                    &self.source_player_order,
                    &self.pass_start_class3_slots,
                    &self.pass_start_class5_model_slots,
                )?;
            }
            (ExistingHandler::TerrainStripController, SourceRoute::Imported) => {
                self.owner.step_imported_terrain_strip(source_slot)?;
            }
            (
                ExistingHandler::TerrainStripController,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::TerrainStripCloseTrigger,
                    ..
                }),
            ) => {
                self.owner
                    .step_dynamic_terrain_strip_close_trigger(source_slot)?;
            }
            (ExistingHandler::TreeLifecycle, SourceRoute::Imported) => {
                self.owner.step_imported_tree(source_slot)?;
            }
            (ExistingHandler::Stone, SourceRoute::Imported) => {
                self.owner.step_imported_stone(source_slot)?;
            }
            (ExistingHandler::Model9Family, SourceRoute::Imported) => self.owner.visit_model9(
                source_slot,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
            )?,
            (ExistingHandler::MultipartFamily, route)
                if super::super::multipart::handles_multipart(visit, route) =>
            {
                self.owner.visit_multipart(
                    self.pass,
                    source_slot,
                    visit,
                    &self.pass_start_class5_model_slots,
                    &self.pass_start_class3_slots,
                    &self.effect_lists,
                    route,
                )?
            }
            (ExistingHandler::ArcherFamily, SourceRoute::Dynamic(row)) => self.owner.visit_archer(
                self.pass,
                source_slot,
                row.kind,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
            )?,
            (ExistingHandler::Class10Effects, SourceRoute::Imported) => {
                self.owner.visit_class10_effect(
                    self.pass,
                    source_slot,
                    self.player_entity_index,
                    &mut self.player_position,
                    &self.effect_lists,
                )?
            }
            (ExistingHandler::PlayerFlight, SourceRoute::Player) => {
                if source_slot != self.player_entity_index
                    && let Some(commands) = self.additional_commands
                    && let Some(slot) = self.owner.human_slot_for_entity(source_slot)
                {
                    return self.owner.with_human(slot, |owner| {
                        let mut position = owner.state.position;
                        owner.visit_player_flight(
                            self.pass,
                            commands[slot],
                            self.flight_tuning,
                            self.evidence,
                            source_slot,
                            source_slot,
                            &mut position,
                            &self.effect_lists,
                        )
                    });
                }
                self.owner.visit_player_flight(
                    self.pass,
                    self.latched_command,
                    self.flight_tuning,
                    self.evidence,
                    source_slot,
                    self.player_entity_index,
                    &mut self.player_position,
                    &self.effect_lists,
                )?
            }
            (ExistingHandler::SpellHolderAndPickup, SourceRoute::SpeedPickup) => {
                self.owner.visit_speed_pickup(
                    self.pass,
                    source_slot,
                    self.player_entity_index,
                    &mut self.player_position,
                )?
            }
            (ExistingHandler::SpellHolderAndPickup, SourceRoute::ImportedSpellSource) => {
                self.owner.visit_imported_spell(
                    self.pass,
                    source_slot,
                    self.player_entity_index,
                    &mut self.player_position,
                    &self.source_player_order,
                )?
            }
            (ExistingHandler::BadStone, SourceRoute::BadStone) => {
                match self.owner.step_bad_stone_action_9(source_slot) {
                    Ok(step) => self.owner.push_dispatch_effect(Mc2DispatchEvent::BadStone {
                        pass: self.pass,
                        step,
                    }),
                    Err(error) => self.owner.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass: self.pass,
                        source_slot,
                        message: error.to_string(),
                    }),
                }
            }
            (ExistingHandler::BadStone, SourceRoute::Imported) => {
                let live = &mut self.owner.session.state.live;
                crate::world::scenery::bad_stones::step(
                    &mut live.arena,
                    &live.terrain,
                    source_slot,
                )?;
            }
            (ExistingHandler::Class10Effects, SourceRoute::House) => {
                self.owner.visit_house(self.pass, source_slot)?
            }
            (
                ExistingHandler::BuilderFamily
                | ExistingHandler::VillagerFamily
                | ExistingHandler::BuilderVillagerPostBuild
                | ExistingHandler::TraderFamily,
                SourceRoute::Villager,
            ) => self.owner.visit_villager(
                self.pass,
                source_slot,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.pass_start_settlement_building_slots,
            )?,
            (ExistingHandler::Dolmen, SourceRoute::Dolmen) => {
                self.owner.visit_dolmen(self.pass, source_slot)?
            }
            (ExistingHandler::CastleRoot, SourceRoute::CastleRoot) => {
                self.owner.visit_castle_root(
                    self.pass,
                    source_slot,
                    &self.pass_start_class3_slots,
                    &self.effect_lists,
                    &self.pass_start_castle_root_slots,
                )?
            }
            (
                ExistingHandler::DragonFamily,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredClass5,
                    ..
                }),
            ) => self.owner.visit_dragon(
                self.pass,
                source_slot,
                &self.goat_players,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
            )?,
            (
                ExistingHandler::FireflyFamily,
                SourceRoute::Dynamic(ArenaCursorRow {
                    kind: ArenaObjectKind::AuthoredClass5,
                    ..
                }),
            ) => self.owner.visit_firefly(
                self.pass,
                source_slot,
                &self.goat_players,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
            )?,
            (
                ExistingHandler::TreeLifecycle
                | ExistingHandler::CastleRoot
                | ExistingHandler::DragonFamily
                | ExistingHandler::ManaCarrier
                | ExistingHandler::MultipartFamily
                | ExistingHandler::Model9Family
                | ExistingHandler::BuilderFamily
                | ExistingHandler::VillagerFamily
                | ExistingHandler::BuilderVillagerPostBuild
                | ExistingHandler::TraderFamily
                | ExistingHandler::ProjectileFamily
                | ExistingHandler::Model6ProjectileChild
                | ExistingHandler::Class10Effects
                | ExistingHandler::SwitchProducers
                | ExistingHandler::ObjectiveSwitch
                | ExistingHandler::Class14Events
                | ExistingHandler::SpellHolderAndPickup
                | ExistingHandler::BeeFamily
                | ExistingHandler::CastleAuxiliary,
                SourceRoute::Dynamic(row),
            ) => self.owner.visit_dynamic_carrier(
                self.pass,
                source_slot,
                self.player_entity_index,
                &mut self.player_position,
                &self.source_player_order,
                &self.pass_start_mana_sphere_slots,
                &self.pass_start_class5_model_slots,
                &self.pass_start_class3_slots,
                &self.effect_lists,
                &self.pass_start_capture_slots,
                &self.pass_start_settlement_building_slots,
                &self.pass_start_castle_auxiliary_membership,
                row,
            )?,
            (ExistingHandler::GoatFamily, SourceRoute::Goat) => self.owner.visit_goat(
                self.pass,
                source_slot,
                &self.goat_players,
                &mut self.goat_begin_events,
            )?,
            (
                ExistingHandler::NyphurPlayer | ExistingHandler::PlayerFlight,
                SourceRoute::Nyphur,
            ) => self.owner.visit_rival_flight(
                self.pass,
                source_slot,
                self.player_entity_index,
                &self.pass_start_class3_slots,
                &self.effect_lists,
            )?,
            (ExistingHandler::SpellHolderAndPickup, SourceRoute::PossessionHolder) => {
                self.owner.visit_possession_holder(source_slot);
            }
            (ExistingHandler::SpellHolderAndPickup, SourceRoute::CastleHolder) => {
                self.owner.step_castle_holder_source_slot(source_slot);
            }
            (ExistingHandler::SpellHolderAndPickup, SourceRoute::FireballHolder) => {
                self.owner.visit_fireball_holder(source_slot)?;
            }
            (handler, route) => {
                return Err(format!(
                    "registry handler {handler:?} has no Level 2 delegate for {route:?}"
                ));
            }
        }
        Ok(())
    }
}
