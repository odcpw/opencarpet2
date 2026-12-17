//! Source-ordered creature proximity callbacks on membership frozen at pass start.
use crate::campaign::dispatch::ExistingHandler;
use crate::campaign::source_arena::{CreatureRuntimeIdentity, CreatureRuntimeRole};
use crate::level_definition::CreatureKind;

use std::collections::BTreeSet;

use crate::FlightState;
use crate::Position;
use crate::campaign::source_arena::SourceArena;
use crate::native_world::{
    EntitySnapshot, ParticleParameter, RuntimeSnapshot, SessionTerrain,
    creatures::rival_wizards::RivalWizardRoster,
    creatures::archer::mc2::{self as archer, ArcherStepResult},
};
use crate::native_world::{SettlementState, creatures};

/// Traverse remc2's dword_38519 class-3 list in its linked order. Equal-distance
/// targets retain the same tie break as the source. Goat action 10 includes
/// only model 0, while Bee targeting admits every live class-3 model.
pub(super) fn class_three_targets<T>(
    entities: &[EntitySnapshot],
    player: u16,
    player_position: Position,
    model: Option<u8>,
    target: impl Fn(u16, Position, u32) -> T,
) -> Vec<T> {
    let eligible = entities
        .iter()
        .filter(|entity| {
            entity.index != 0
                && entity.active
                && entity.class == 3
                && entity.life >= 0
                && model.is_none_or(|model| entity.model == model)
        })
        .map(|entity| entity.index)
        .collect::<BTreeSet<_>>();
    let linked = eligible
        .iter()
        .filter_map(|index| entities[usize::from(*index)].next_relation)
        .collect::<BTreeSet<_>>();
    let Some(mut current) = eligible
        .iter()
        .copied()
        .find(|index| !linked.contains(index))
    else {
        return Vec::new();
    };
    let mut visited = BTreeSet::new();
    let mut targets = Vec::with_capacity(eligible.len());
    while current != 0 && visited.insert(current) {
        let Some(entity) = entities.get(usize::from(current)) else {
            break;
        };
        if eligible.contains(&current) {
            let position = if entity.index == player {
                player_position
            } else {
                entity.position
            };
            targets.push(target(entity.index, position, entity.control_flags));
        }
        current = entity.next_relation.unwrap_or(0);
    }
    targets
}

pub(super) fn prepare_proximity(
    arena: &mut SourceArena,
    ordinary: &mut SettlementState,
    families: &[Vec<u16>; 29],
    players: &[Position],
) {
    arena.step_raw_creature_proximity_for_players(&families[17], players);
    arena.step_raw_creature_proximity_for_players(&families[16], players);
    arena.step_raw_creature_proximity_for_players(&families[18], players);
    arena.step_raw_creature_proximity_for_players(&families[21], players);
    arena.step_raw_creature_proximity_for_players(&families[26], players);
    arena.step_raw_creature_proximity_for_players(&families[28], players);
    arena.step_raw_creature_proximity_for_players(&families[27], players);
    creatures::bee::mc2::proximity_prepass_in_arena_for_players(arena, &families[2], players);
    arena.step_raw_creature_proximity_for_players(&families[20], players);
    arena.step_raw_creature_proximity_for_players(&families[22], players);
    arena.step_opening_creature_proximity_for_players(families, players);
    creatures::settlements::runtime::proximity_prepass_for_players(
        arena, ordinary, families, players,
    );
    arena.step_raw_creature_proximity_for_players(&families[24], players);
}

pub(super) struct ArcherVisit<'a> {
    pub arena: &'a mut SourceArena,
    pub terrain: &'a mut SessionTerrain,
    pub runtime: &'a mut RuntimeSnapshot,
    pub player: &'a mut FlightState,
    pub rivals: &'a mut RivalWizardRoster,
    pub particles: &'a [ParticleParameter],
}

impl ArcherVisit<'_> {
    pub(super) fn step(
        self,
        source_slot: u16,
        frozen_models: &[Vec<u16>; 29],
        frozen_players: &[u16],
    ) -> Result<ArcherStepResult, String> {
        let player = self.player.entity_index;
        let mut alerts = vec![(player, archer::player_target_ticks(self.arena, player))];
        for &slot in frozen_players {
            if slot != player
                && self
                    .arena
                    .entities
                    .get(usize::from(slot))
                    .is_some_and(|row| row.active && row.class == 3 && row.model == 0)
            {
                alerts.push((slot, archer::player_target_ticks(self.arena, slot)));
            }
        }
        for (handle, ai) in self.rivals.iter() {
            if self.arena.handle(handle.source_slot) != Some(handle) {
                continue;
            }
            let state = ai.common_upkeep(0);
            alerts.push((state.source_slot, state.word_0x248 as u16));
        }
        let step = archer::step_source_runtime(
            self.arena,
            self.runtime,
            self.terrain,
            self.particles,
            source_slot,
            frozen_models,
            frozen_players,
            &alerts,
        )?;
        if let Some(target) = step.effects.player_alert_entity {
            if target == player
                || (frozen_players.contains(&target)
                    && self
                        .arena
                        .entities
                        .get(usize::from(target))
                        .is_some_and(|row| row.active && row.class == 3 && row.model == 0))
            {
                archer::set_player_alert_ticks(self.arena, target);
            }
        }
        if step.effects.target_feedback_entity == Some(player) {
            self.player.music_countdown = 100;
        }
        if let Some(target) = step.effects.player_alert_entity
            && let Some(ai) = self.rivals.get_mut_in_arena(self.arena, target)
        {
            ai.apply_class5_player_feedback(target);
        }
        Ok(step)
    }
}

pub(super) fn validate_creature(
    source_slot: u16,
    creature_identity: Option<CreatureRuntimeIdentity>,
    handler: ExistingHandler,
) -> std::result::Result<(), String> {
    match (creature_identity, handler) {
        (Some(identity), actual) => {
            if identity.role == CreatureRuntimeRole::Root
                && identity.raw_model.and_then(
                    crate::campaign::mc2_level_definition::Mc2LevelDefinition::creature_for_model,
                ) != Some(identity.kind)
            {
                return Err(format!(
                    "creature source slot {source_slot} is semantic {}, but the MC2 row carries raw model {:?}",
                    identity.kind.as_str(),
                    identity.raw_model
                ));
            }
            let expected = match (identity.kind, identity.role) {
                (CreatureKind::Creature18, _) => Some(&[ExistingHandler::Creature18][..]),
                (CreatureKind::Creature21, _) => Some(&[ExistingHandler::Creature21][..]),
                (CreatureKind::Creature27, _) => Some(&[ExistingHandler::Creature27][..]),
                (CreatureKind::FinalBoss, _) => Some(&[ExistingHandler::FinalBoss][..]),
                (CreatureKind::Wyvern, _) => Some(&[ExistingHandler::Wyvern][..]),
                (CreatureKind::Creature17, _) => Some(&[ExistingHandler::Creature17][..]),
                (CreatureKind::Creature23, _) => Some(&[ExistingHandler::Creature23][..]),
                (CreatureKind::Creature26, _) => Some(&[ExistingHandler::Creature26][..]),
                (CreatureKind::Creature28, _) => Some(&[ExistingHandler::Creature28][..]),
                (CreatureKind::Cymmerian, _) => Some(&[ExistingHandler::Cymmerian][..]),
                (CreatureKind::Spider, _) => Some(&[ExistingHandler::Spider][..]),
                (CreatureKind::Creature22, _) => Some(&[ExistingHandler::Creature22][..]),
                (CreatureKind::Creature24, _) => Some(&[ExistingHandler::Creature24][..]),
                (
                    CreatureKind::Dragon,
                    CreatureRuntimeRole::MultipartPart,
                ) => Some(
                    &[
                        ExistingHandler::MultipartFamily,
                        ExistingHandler::DragonFamily,
                    ][..],
                ),
                (_, CreatureRuntimeRole::MultipartPart) => {
                    Some(&[ExistingHandler::MultipartFamily][..])
                }
                (CreatureKind::Dragon, _) => Some(&[ExistingHandler::DragonFamily][..]),
                (CreatureKind::Goat, _) => Some(&[ExistingHandler::GoatFamily][..]),
                (CreatureKind::Bee, _) => Some(&[ExistingHandler::BeeFamily][..]),
                (CreatureKind::Worm, _) => Some(&[ExistingHandler::MultipartFamily][..]),
                (CreatureKind::Archer, _) => Some(&[ExistingHandler::ArcherFamily][..]),
                (CreatureKind::CastleDefender, _) => Some(&[ExistingHandler::CastleAuxiliary][..]),
                (CreatureKind::Skeleton, _) => Some(&[ExistingHandler::Model9Family][..]),
                (CreatureKind::Builder, _) => Some(
                    &[
                        ExistingHandler::BuilderFamily,
                        ExistingHandler::BuilderVillagerPostBuild,
                        // Source action 96 hands model 12 to action 105;
                        // its unchanged model then uses townie 104..111.
                        ExistingHandler::VillagerFamily,
                    ][..],
                ),
                (CreatureKind::Villager, _) => Some(
                    &[
                        ExistingHandler::VillagerFamily,
                        ExistingHandler::BuilderVillagerPostBuild,
                    ][..],
                ),
                (CreatureKind::Trader, _) => Some(&[ExistingHandler::TraderFamily][..]),
                (CreatureKind::Firefly, _) => Some(&[ExistingHandler::FireflyFamily][..]),
            };
            if expected.is_some_and(|handlers| handlers.contains(&actual)) {
                Ok(())
            } else {
                Err(format!(
                    "creature source slot {source_slot} is semantic {}, but the MC2 selector resolved {actual:?}",
                    identity.kind.as_str()
                ))
            }
        }
        (
            None,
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
            | ExistingHandler::Creature22
            | ExistingHandler::Creature24
            | ExistingHandler::Spider
            | ExistingHandler::FireflyFamily,
        ) => Err(format!(
            "creature source slot {source_slot} has no package-authored semantic identity"
        )),
        _ => Ok(()),
    }
}
