use super::spell_dispatch::HolderStorage;
use crate::Position;
use crate::native_world::{
    ArenaCursorRow, ArenaObjectKind, Mc2DispatchEvent, Mc2Simulation, area_damage, economy,
};
use std::collections::BTreeSet;

impl Mc2Simulation {
    pub(super) fn visit_dynamic_carrier(
        &mut self,
        pass: u8,
        source_slot: u16,
        player_entity_index: u16,
        player_position: &mut Position,
        source_player_order: &[usize],
        pass_start_mana_sphere_slots: &BTreeSet<u16>,
        pass_start_class5_model_slots: &[Vec<u16>; 29],
        pass_start_class3_slots: &[u16],
        effect_lists: &area_damage::EffectLists,
        pass_start_capture_slots: &[u16],
        pass_start_settlement_building_slots: &[u16],
        pass_start_castle_auxiliary_membership: &economy::castle_children::CastleAuxiliaryMembership,
        row: ArenaCursorRow,
    ) -> std::result::Result<(), String> {
        if row.kind == ArenaObjectKind::FireballProjectile {
            return self.visit_fireball_projectile(
                pass,
                source_slot,
                row.kind,
                pass_start_capture_slots,
                pass_start_class3_slots,
                pass_start_class5_model_slots,
                effect_lists,
            );
        }
        if matches!(
            row.kind,
            ArenaObjectKind::DeathBurst
                | ArenaObjectKind::Model17SpawnedChild
                | ArenaObjectKind::AuthoredModel17
                | ArenaObjectKind::AuthoredModel1
                | ArenaObjectKind::AuthoredModel5WaterSplash
                | ArenaObjectKind::AuthoredModel6
                | ArenaObjectKind::AuthoredModel13
                | ArenaObjectKind::Model13SpawnedChild
                | ArenaObjectKind::Model59SmokeChild
                | ArenaObjectKind::AuthoredModel59
                | ArenaObjectKind::AuthoredModel76
        ) {
            self.step_shared_effect_source(
                source_slot,
                Some(row.kind),
                effect_lists,
                player_entity_index,
                *player_position,
            )?;
            self.append_new_economy_events(pass, source_slot);
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: row.kind,
            });
            return Ok(());
        }
        if row.kind == ArenaObjectKind::HouseResident {
            self.visit_house_resident(
                pass,
                source_slot,
                pass_start_settlement_building_slots,
                pass_start_class5_model_slots,
                pass_start_class3_slots,
            )?;
            return Ok(());
        }
        if row.kind == ArenaObjectKind::AuthoredModel45 {
            if let Some(target_group) = self
                .session
                .state
                .live
                .arena
                .authored_model45()
                .iter()
                .find(|source| source.source_entity_index == source_slot)
                .map(|source| source.target_group)
                .filter(|target_group| *target_group != 0)
            {
                self.activate_authored_spell_group(pass, source_slot, target_group);
            }
        }
        if matches!(
            row.kind,
            ArenaObjectKind::SpellPickup | ArenaObjectKind::SpellReplacement
        ) && self.visit_dynamic_starting_holder(
            pass,
            source_slot,
            row.kind,
            player_entity_index,
        )? {
            return Ok(());
        }
        if matches!(
            row.kind,
            ArenaObjectKind::SpellPickup | ArenaObjectKind::SpellReplacement
        ) && self.visit_active_effect_holder(pass, source_slot, HolderStorage::Dynamic)?
        {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: row.kind,
            });
            return Ok(());
        }
        let live = if row.kind == ArenaObjectKind::SpellPickup {
            self.step_dynamic_pickup_or_holder(
                pass,
                source_slot,
                player_entity_index,
                *player_position,
                source_player_order,
            )
        } else if row.kind == ArenaObjectKind::SpeedTrail {
            self.session
                .state
                .live
                .arena
                .objects
                .step_speed_trail(source_slot)
        } else if row.kind == ArenaObjectKind::SpellReplacement {
            self.step_dynamic_spell_replacement(
                pass,
                source_slot,
                player_entity_index,
                *player_position,
                source_player_order,
            )
        } else {
            self.step_dynamic_arena_with_sphere_membership(
                pass,
                source_slot,
                row.kind,
                Some(pass_start_mana_sphere_slots),
                Some(pass_start_castle_auxiliary_membership),
                Some((pass_start_class5_model_slots, pass_start_class3_slots)),
                Some(pass_start_settlement_building_slots),
                Some(effect_lists),
            )
        };
        self.append_new_economy_events(pass, source_slot);
        if live {
            self.push_dispatch_effect(Mc2DispatchEvent::DynamicArena {
                pass,
                source_slot,
                kind: row.kind,
            });
        }
        Ok(())
    }

    /// Dispatch one live dynamic row. The source class-10/model-1 burst
    /// handler applies its `life-- < 0` drawing gate; all dynamic families
    /// remain on the shared cursor and reclaim policy.
    pub(in crate::native_world) fn step_dynamic_arena(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
    ) -> bool {
        let auxiliary_membership = self
            .session
            .state
            .live
            .arena
            .objects
            .castle_auxiliary_membership(&self.session.state.live.arena.entities);
        self.step_dynamic_arena_with_sphere_membership(
            pass,
            source_slot,
            kind,
            None,
            Some(&auxiliary_membership),
            None,
            None,
            None,
        )
    }

    pub(super) fn step_dynamic_arena_with_sphere_membership(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
        sphere_membership: Option<&BTreeSet<u16>>,
        auxiliary_membership: Option<&economy::castle_children::CastleAuxiliaryMembership>,
        settlement_memberships: Option<(&[Vec<u16>; 29], &[u16])>,
        settlement_buildings: Option<&[u16]>,
        effect_lists: Option<&area_damage::EffectLists>,
    ) -> bool {
        let live = match kind {
            ArenaObjectKind::CastleProjectile => {
                self.step_dynamic_castle_projectile(pass, source_slot, effect_lists)
            }
            ArenaObjectKind::FireballProjectile => {
                self.step_dynamic_fireball_projectile(pass, source_slot, settlement_memberships)
            }
            ArenaObjectKind::PossessionProjectile => {
                self.step_dynamic_possession_projectile(pass, source_slot, effect_lists)
            }
            ArenaObjectKind::PossessionEffect => {
                let live = &mut self.session.state.live;
                live.arena
                    .step_possession_effect_source(source_slot, &mut live.ordinary.houses)
            }
            ArenaObjectKind::CastleDefender => {
                self.step_dynamic_castle_defender(pass, source_slot)
            }
            ArenaObjectKind::ManaSphere => {
                match self.step_mana_sphere_source_slot(source_slot) {
                    Ok(live) => live,
                    Err(error) => {
                        self.push_dispatch_effect(Mc2DispatchEvent::Error {
                            pass,
                            source_slot,
                            message: error.to_string(),
                        });
                        false
                    }
                }
            }
            ArenaObjectKind::ManaCarrier => {
                let terrain = &self.session.state.live.terrain;
                self.session
                    .state
                    .live
                    .arena
                    .step_mana_carrier_slot(source_slot, terrain)
            }
            ArenaObjectKind::DeathBurst => {
                self.step_dynamic_death_burst(pass, source_slot, kind, effect_lists)
            }
            ArenaObjectKind::PlayerDeathMarker => {
                self.step_dynamic_player_death_marker(pass, source_slot)
            }
            ArenaObjectKind::SpellReplacement => self
                .session
                .state
                .live
                .arena
                .step_spell_replacement_slot(source_slot),
            ArenaObjectKind::SpellPickup => self
                .session
                .state
                .live
                .arena
                .step_spell_pickup_slot(source_slot),
            ArenaObjectKind::SpeedTrail => self
                .session
                .state
                .live
                .arena
                .step_speed_trail(source_slot),
            ArenaObjectKind::TerrainStripCloseTrigger => self
                .step_dynamic_terrain_strip_close_trigger(source_slot)
                .is_ok(),
            ArenaObjectKind::AuthoredModel1 => self
                .session
                .state
                .live
                .arena
                .step_authored_model1_slot(source_slot),
            ArenaObjectKind::AuthoredModel45 => self
                .session
                .state
                .live
                .arena
                .step_authored_model45_slot(source_slot),
            ArenaObjectKind::AuthoredModel13 => {
                let terrain = &self.session.state.live.terrain;
                self.session
                    .state
                    .live
                    .arena
                    .step_authored_model13_slot(source_slot, terrain)
            }
            ArenaObjectKind::BeeCreature => {
                self.step_dynamic_bee_creature(pass, source_slot, settlement_memberships)
            }
            ArenaObjectKind::Model13SpawnedChild => {
                let terrain = &self.session.state.live.terrain;
                self.session
                    .state
                    .live
                    .arena
                    .step_model13_spawned_child_slot(source_slot, terrain)
            }
            ArenaObjectKind::AuthoredModel6 => {
                let terrain = &self.session.state.live.terrain;
                self.session
                    .state
                    .live
                    .arena
                    .step_authored_model6_slot(source_slot, terrain)
            }
            ArenaObjectKind::Model6SpawnedChild => {
                let terrain = &self.session.state.live.terrain;
                self.session
                    .state
                    .live
                    .arena
                    .step_model6_spawned_child_slot(source_slot, terrain)
            }
            ArenaObjectKind::AuthoredModel17 => self
                .session
                .state
                .live
                .arena
                .step_authored_model17_slot(source_slot),
            ArenaObjectKind::Model17SpawnedChild => {
                self.step_dynamic_model17_spawned_child(source_slot)
            }
            ArenaObjectKind::AuthoredModel22 => {
                self.step_dynamic_authored_model22(pass, source_slot, effect_lists)
            }
            ArenaObjectKind::Model22SpawnedChild => self
                .session
                .state
                .live
                .arena
                .step_model22_spawned_child_slot(source_slot),
            ArenaObjectKind::AuthoredModel76 => {
                self.step_dynamic_authored_model76(source_slot)
            }
            ArenaObjectKind::Model76Child => self
                .session
                .state
                .live
                .arena
                .step_model76_child_slot(source_slot),
            ArenaObjectKind::Model76TailSpawn => self
                .session
                .state
                .live
                .arena
                .step_model76_tail_spawn_slot(source_slot),
            ArenaObjectKind::AuthoredClass14 => {
                self.step_authored_class14(source_slot)
            }
            ArenaObjectKind::AuthoredClass5 => self.step_dynamic_authored_class5(
                pass,
                source_slot,
                settlement_memberships,
                settlement_buildings,
            ),
            ArenaObjectKind::AuthoredDragonPart => {
                self.step_dynamic_authored_dragon_part(pass, source_slot)
            }
            ArenaObjectKind::AuthoredClass5Model3Child => {
                self.step_dynamic_authored_class5_model3_child(source_slot)
            }
            ArenaObjectKind::AuthoredClass5ArcherChild => {
                self.step_dynamic_authored_class5_archer_child(pass, source_slot)
            }
            ArenaObjectKind::HouseResident => {
                unreachable!("settlement callback owns its fallible terrain/house sink")
            }
            ArenaObjectKind::AuthoredSwitchProducer => {
                self.step_authored_switch_producer(pass, source_slot)
            }
            ArenaObjectKind::AuthoredTree => {
                self.step_authored_tree(pass, source_slot)
            }
            ArenaObjectKind::AuthoredModel32 => {
                self.step_authored_model32(pass, source_slot)
            }
            ArenaObjectKind::AuthoredModel59 => {
                unreachable!("checkpoint emitter uses the shared effect source callback")
            }
            ArenaObjectKind::Model59SmokeChild => {
                unreachable!("checkpoint smoke uses the shared effect source callback")
            }
            ArenaObjectKind::AuthoredModel53 => {
                self.step_dynamic_authored_model53(source_slot)
            }
            ArenaObjectKind::AuthoredModel5WaterSplash => self
                .session
                .state
                .live
                .arena
                .step_authored_model5_water_splash_slot(
                    source_slot,
                    &self.session.definition.presentation.particles,
                ),
            ArenaObjectKind::BeyondSightPulseEffect => self
                .session
                .state
                .live
                .arena
                .step_beyond_sight_pulse_effect_slot(source_slot),
            ArenaObjectKind::ManaAttraction => match sphere_membership {
                Some(membership) => self
                    .session
                    .state
                    .live
                    .arena
                    .step_mana_attraction_slot_with_sphere_membership(source_slot, membership),
                None => self
                    .session
                    .state
                    .live
                    .arena
                    .step_mana_attraction_slot(source_slot),
            },
            ArenaObjectKind::CastleRoot
            | ArenaObjectKind::CastleChild
            | ArenaObjectKind::CastleAuxiliary
            | ArenaObjectKind::CastleController => {
                self.step_dynamic_castle_family(pass, source_slot, kind, auxiliary_membership)
            }
        };
        live
    }
}
