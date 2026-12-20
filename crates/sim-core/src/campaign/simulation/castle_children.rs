//! Scheduled Castle children, defense controllers and deferred holder releases.
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    ArenaObjectKind, CampaignSpellState, GoatFamily, MapType, Mc2DispatchEvent, Mc2Simulation,
    ParticleCollisionShapes, ParticleParameter, PlayerSnapshot, SessionTerrain, SettlementState,
    area_damage, economy, source_target,
};
use crate::{FlightEvent, FlightState};

#[derive(Default)]
struct CastleChildOutcome {
    live: bool,
    mailbox: Option<(u16, u16)>,
    clear_holder_owner: Option<u16>,
    sound: Option<(u16, u16)>,
    error: Option<String>,
}

struct CastleChildVisit<'a> {
    arena: &'a mut SourceArena,
    terrain: &'a mut SessionTerrain,
    spells: &'a CampaignSpellState,
    goats: &'a mut GoatFamily,
    ordinary: &'a mut SettlementState,
    player: &'a FlightState,
    players: &'a [PlayerSnapshot],
    player_life: i32,
    particles: &'a [ParticleParameter],
    collision_shapes: ParticleCollisionShapes<'a>,
}

fn castle_target_context<'a>(
    spells: &'a CampaignSpellState,
    goats: &'a GoatFamily,
    ordinary: &'a SettlementState,
    player: &FlightState,
    player_life: i32,
    map_type: MapType,
    collision_shapes: ParticleCollisionShapes<'a>,
) -> source_target::Context<'a> {
    source_target::Context {
        spells: Some(spells),
        map_type: Some(map_type),
        player: Some((player.entity_index, player.position, player_life)),
        player_orientation: Some((player.yaw, player.roll_accumulator)),
        collision_shapes,
        ..source_target::Context::from_ordinary(goats, ordinary)
    }
}

impl CastleChildVisit<'_> {
    fn step(
        &mut self,
        slot: u16,
        membership: Option<&economy::castle_children::CastleAuxiliaryMembership>,
    ) -> Result<CastleChildOutcome, String> {
        let product = self
            .arena
            .castle_children()
            .iter()
            .find(|row| {
                row.active
                    && row.source_entity_index == slot
                    && row.source_class == 10
                    && row.model == 43
                    && row.action == 45
            })
            .copied();
        if let Some(product) = product {
            let target_slot = self
                .players
                .iter()
                .find(|row| row.entity_index == product.id_entity_index)
                .map_or(0, |row| {
                    u16::from_le_bytes([row.record[42], row.record[43]])
                });
            let context = castle_target_context(
                self.spells,
                self.goats,
                self.ordinary,
                self.player,
                self.player_life,
                self.terrain.map_type(),
                self.collision_shapes,
            );
            let target = if product.life >= 0 && product.control_flags & 2 == 0 {
                source_target::castle_upgrade_target(self.arena, context, target_slot)?
            } else {
                None
            };
            if product.life >= 0 {
                source_target::advance_castle_upgrade_frame(self.arena, slot);
            }
            let visit = self
                .arena
                .objects
                .step_castle_upgrade_product_with_target(slot, target);
            return Ok(CastleChildOutcome {
                live: visit.live,
                mailbox: visit.hit_owner.map(|owner| (target_slot, owner)),
                clear_holder_owner: visit.clear_holder_owner,
                ..Default::default()
            });
        }
        if crate::native_world::castle_defense::is_controller(self.arena, slot) {
            let context = castle_target_context(
                self.spells,
                self.goats,
                self.ordinary,
                self.player,
                self.player_life,
                self.terrain.map_type(),
                self.collision_shapes,
            );
            return Ok(
                match crate::native_world::castle_defense::step(
                    self.arena,
                    self.terrain,
                    self.particles,
                    context,
                    slot,
                    self.player.entity_index,
                ) {
                    Ok(step) => CastleChildOutcome {
                        live: step.live,
                        sound: step.sound,
                        ..Default::default()
                    },
                    Err(message) => CastleChildOutcome {
                        error: Some(message),
                        ..Default::default()
                    },
                },
            );
        }
        let current_membership;
        let membership = match membership {
            Some(membership) => membership,
            None => {
                current_membership = self
                    .arena
                    .objects
                    .castle_auxiliary_membership(&self.arena.entities);
                &current_membership
            }
        };
        Ok(
            match self.arena.step_castle_build_source(
                slot,
                self.terrain,
                Some(area_damage::ActorDomains::new(self.goats, self.ordinary)),
            ) {
                Ok(Some(live)) => CastleChildOutcome {
                    live,
                    ..Default::default()
                },
                Ok(None) => CastleChildOutcome {
                    live: self.arena.objects.step_castle_child_terminal_slot(
                        slot,
                        &mut self.arena.entities,
                        membership,
                        self.terrain,
                    ),
                    ..Default::default()
                },
                Err(message) => CastleChildOutcome {
                    error: Some(message),
                    ..Default::default()
                },
            },
        )
    }
}

impl Mc2Simulation {
    /// Visit the Castle family and publish deferred holder releases after the
    /// callback. Early errors return before that common family cleanup.
    pub(super) fn step_dynamic_castle_family(
        &mut self,
        pass: u8,
        source_slot: u16,
        kind: ArenaObjectKind,
        auxiliary_membership: Option<&economy::castle_children::CastleAuxiliaryMembership>,
    ) -> bool {
        let live = match kind {
            ArenaObjectKind::CastleAuxiliary => {
                self.step_dynamic_castle_auxiliary(pass, source_slot, auxiliary_membership)
            }
            ArenaObjectKind::CastleChild | ArenaObjectKind::CastleController => {
                let outcome = {
                    let live = &mut self.session.state.live;
                    CastleChildVisit {
                        arena: &mut live.arena,
                        terrain: &mut live.terrain,
                        spells: &live.shared_spells,
                        goats: &mut live.goats,
                        ordinary: &mut live.ordinary,
                        player: &live.core.state,
                        players: &live.core.players,
                        player_life: live.player_life,
                        particles: &self.session.definition.presentation.particles,
                        collision_shapes: self.session.definition.collision_shapes(),
                    }
                    .step(source_slot, auxiliary_membership)
                };
                let outcome = match outcome {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.push_dispatch_effect(Mc2DispatchEvent::Error {
                            pass,
                            source_slot,
                            message,
                        });
                        return false;
                    }
                };
                if let Some((target_slot, owner)) = outcome.mailbox {
                    self.session
                        .state
                        .live
                        .arena
                        .write_castle_upgrade_mailbox(target_slot, owner);
                }
                if let Some(owner) = outcome.clear_holder_owner
                    && let Err(message) = self.commit_castle_holder_source_update(owner, false)
                {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                    return false;
                }
                if let Some((entity_index, sound_id)) = outcome.sound {
                    self.session.state.live.shared_spells.emit_flight_effect(
                        FlightEvent::PrepareSound {
                            #[cfg(test)]
                            audio_site: crate::MissionAudioSite::CastleDefenseFirstShot,
                            entity_index,
                            player_index: -1,
                            sound_id,
                        },
                    );
                }
                if let Some(message) = outcome.error {
                    self.push_dispatch_effect(Mc2DispatchEvent::Error {
                        pass,
                        source_slot,
                        message,
                    });
                }
                outcome.live
            }
            ArenaObjectKind::CastleRoot => true,
            _ => unreachable!("Castle family callback requires a Castle carrier"),
        };
        let owners = self
            .session
            .state
            .live
            .arena
            .take_castle_upgrade_holder_clear_owners();
        for owner in owners {
            if let Err(message) = self.commit_castle_holder_source_update(owner, false) {
                self.push_dispatch_effect(Mc2DispatchEvent::Error {
                    pass,
                    source_slot,
                    message,
                });
                return false;
            }
        }
        live
    }
}
