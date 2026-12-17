//! Sound preparation from the current listener and source-slot observations.

use crate::campaign::source_arena::SourceArena;
use crate::native_world::source_target;
use crate::native_world::{CastleChild, CastleState, EconomyEvent};
use crate::{FlightEvent, FlightState, PreparedEventSoundCommand};

/// Independent recording formats govern source lookup and which sounds enter the journal.
#[derive(Clone, Copy)]
pub(super) struct AudioHistory {
    pub(super) legacy_economy: bool,
    pub(super) legacy_possession: bool,
}

impl AudioHistory {
    pub(super) fn economy_sound(
        self,
        event: EconomyEvent,
        already_published: bool,
    ) -> Option<FlightEvent> {
        if let EconomyEvent::ManaSphereClaimed { owner_entity_index, .. } = event {
            return (!self.legacy_possession).then_some(FlightEvent::PrepareSound {
                #[cfg(test)]
                audio_site: crate::MissionAudioSite::ManaSphereClaim,
                entity_index: owner_entity_index,
                player_index: -1,
                sound_id: crate::spells::possession::POSSESSION_SOUND,
            });
        }
        if self.legacy_economy || already_published {
            return None;
        }
        flight_sound(event)
    }
}

pub(super) fn prepare(
    listener: &FlightState,
    arena: &SourceArena,
    targets: source_target::Context<'_>,
    event: FlightEvent,
    history: AudioHistory,
) -> Option<PreparedEventSoundCommand> {
    let (entity_index, sound_id) = match event {
        FlightEvent::PrepareSound {
            entity_index,
            sound_id,
            ..
        }
        | FlightEvent::EndLoop {
            entity_index,
            sound_id,
            ..
        } => (entity_index, sound_id),
        _ => return None,
    };
    if matches!(sound_id, 1 | 2 | 5 | 31) {
        return Some(crate::PreparedEventSoundCommand {
            command: crate::PositionalSoundCommand {
                relative_x: 0,
                relative_y: 0,
                relative_z: 0,
                distance_xy: 0,
                relative_yaw: 0,
                volume_q15: 0,
                pan_q16: 0x7fff,
                rate_delta_percent: 0,
                sound_flags: 0,
                audible: true,
            },
            play_type: crate::POSITIONAL_SOUND_PLAY_IF_NOT_PLAYING,
        });
    }
    if entity_index == 0 {
        // PrepareEventSound's null source row bypasses position and uses
        // full centred volume. Objective announcements use this branch.
        let mut prepared = crate::prepare_event_sound_command(
            listener.position,
            listener.yaw,
            listener.position,
            sound_id,
            arena.global_rng,
            0,
            0,
        )?;
        prepared.command.volume_q15 = 0x7fff;
        prepared.command.pan_q16 = 0x7fff;
        prepared.command.relative_x = 0;
        prepared.command.relative_y = 0;
        prepared.command.relative_z = 0;
        prepared.command.rate_delta_percent = 0;
        prepared.command.sound_flags = 0;
        prepared.command.audible = true;
        return Some(prepared);
    }
    let (position, flags, source_id, action) = if history.legacy_economy {
        use crate::native_world::ArenaObjectKind;
        match arena.live_arena_kind(entity_index) {
            Some(ArenaObjectKind::AuthoredModel22) if sound_id == 49 => {
                let wind = arena
                    .authored_model22()
                    .iter()
                    .find(|row| row.active && row.source_entity_index == entity_index)?;
                (
                    wind.position,
                    wind.control_flags,
                    wind.entity_id,
                    wind.action,
                )
            }
                Some(ArenaObjectKind::PossessionProjectile) if !history.legacy_possession => {
                let row = arena
                    .objects
                    .possession_projectiles
                    .iter()
                    .find(|row| row.active && row.source_entity_index == entity_index)?;
                (row.position, 0, row.source_id_entity_index, row.action)
            }
                Some(ArenaObjectKind::PossessionEffect) if !history.legacy_possession => {
                let row = arena
                    .objects
                    .possession_effects
                    .iter()
                    .find(|row| row.active && row.source_entity_index == entity_index)?;
                (row.position, 0, row.source_id_entity_index, row.action)
            }
                Some(ArenaObjectKind::FireballProjectile) if !history.legacy_possession => {
                let row = arena
                    .objects
                    .fireball_projectiles
                    .iter()
                    .find(|row| row.active && row.source_entity_index == entity_index)?;
                (row.position, 0, row.owner_entity_index, row.action)
            }
                Some(ArenaObjectKind::CastleProjectile) if !history.legacy_possession => {
                let row = arena
                    .objects
                    .castle_projectiles
                    .iter()
                    .find(|row| row.active && row.source_entity_index == entity_index)?;
                (row.position, 0, row.owner_entity_index, 10)
            }
            _ => {
                let row = arena.entities.get(usize::from(entity_index))?;
                (row.position, row.control_flags, row.source_id, row.action)
            }
        }
    } else if let Ok(Some(view)) = source_target::read(arena, targets, entity_index) {
        let action = arena
            .live_arena_kind(entity_index)
            .and_then(|kind| arena.objects.live_arena_class_action(entity_index, kind))
            .map(|(_, action)| action)
            .or_else(|| {
                arena
                    .entities
                    .get(usize::from(entity_index))
                    .map(|row| row.action)
            })
            .unwrap_or(0);
        (view.position, view.control_flags, view.source_id, action)
    } else {
        let source = arena.entities.get(usize::from(entity_index))?;
        (
            source.position,
            source.control_flags,
            source.source_id,
            source.action,
        )
    };
    if flags & 0x80 != 0 {
        return None;
    }
    let source_position = if entity_index == listener.entity_index {
        listener.position
    } else {
        position
    };
    crate::prepare_event_sound_command(
        listener.position,
        listener.yaw,
        source_position,
        sound_id,
        arena.global_rng,
        source_id,
        action,
    )
}

/// Bind the sound to the pre-callback castle or collector pose when the source supplied one.
pub(super) fn prepare_castle_sound(
    listener: &FlightState,
    arena: &SourceArena,
    event: EconomyEvent,
    castle_source: Option<CastleState>,
    collector_source: Option<CastleChild>,
) -> Option<(FlightEvent, Option<PreparedEventSoundCommand>)> {
    let (source_slot, sound_id) = match event {
        EconomyEvent::CastleConstructionSound {
            source_entity_index,
            sound_id,
        }
        | EconomyEvent::CastleDestructionSound {
            source_entity_index,
            sound_id,
        } => (source_entity_index, sound_id),
        EconomyEvent::CastleDefenderCaveSound {
            defender_slot,
            sound_id,
        } => (defender_slot, sound_id),
        _ => return None,
    };
    // Source60480/605E0 use the Castle's pre-mutation pose;
    // 60D50 uses the collector before its settle position copy.
    // Resolve their typed carriers rather than inactive raw shadows.
    let source = if sound_id == 22 {
        collector_source
            .filter(|source| source.source_entity_index == source_slot)
            .or_else(|| {
                arena
                    .castle_children()
                    .iter()
                    .find(|source| source.source_entity_index == source_slot)
                    .copied()
            })
            .map(|source| {
                (
                    source.position,
                    source.control_flags,
                    source.id_entity_index,
                    source.action,
                )
            })
    } else {
        castle_source
            .filter(|source| source.source_entity_index == source_slot)
            .or_else(|| arena.castle_entry(source_slot).copied())
            .map(|source| {
                (
                    source.position,
                    source.control_flags,
                    source.source_id_entity_index,
                    source.action,
                )
            })
    };
    let audio = source.filter(|source| source.1 & 0x80 == 0).and_then(
        |(position, _, source_id, action)| {
            crate::prepare_event_sound_command(
                listener.position,
                listener.yaw,
                position,
                sound_id,
                0, // These Castle calls have fixed pitch; no RNG draw.
                source_id,
                action,
            )
        },
    );
    Some((
        FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: match sound_id {
                10 => crate::MissionAudioSite::CastleConstruction,
                22 => crate::MissionAudioSite::CastleCollectorCave,
                _ => crate::MissionAudioSite::CastleDestruction,
            },
            entity_index: source_slot,
            player_index: -1,
            sound_id,
        },
        audio,
    ))
}

/// Convert an unhandled economy sound to its public flight event at the dispatcher boundary.
fn flight_sound(event: EconomyEvent) -> Option<FlightEvent> {
    match event {
        EconomyEvent::PreparedSound {
            entity_index,
            player_index,
            sound_id,
            ..
        } => Some(FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: match sound_id {
                4 => crate::MissionAudioSite::PossessionResolution,
                27 => crate::MissionAudioSite::WaterSplashFirstUpdate,
                28 | 33 | 34 => crate::MissionAudioSite::ArcherArrow,
                36 | 37 | 46 => crate::MissionAudioSite::BuilderBuild,
                41 => crate::MissionAudioSite::CountdownSwitch,
                _ => crate::MissionAudioSite::FireballImpact,
            },
            entity_index,
            player_index,
            sound_id,
        }),
        EconomyEvent::FireSphereCollisionSound {
            source_entity_index,
            sound_id,
        } => Some(FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::FireSphereCollision,
            entity_index: source_entity_index,
            player_index: -1,
            sound_id,
        }),
        EconomyEvent::AuthoredClass5Model3Sound {
            source_entity_index,
            sound_id,
        } => Some(FlightEvent::PrepareSound {
            #[cfg(test)]
            audio_site: crate::MissionAudioSite::MultipartAttack,
            entity_index: source_entity_index,
            player_index: -1,
            sound_id,
        }),
        _ => None,
    }
}
