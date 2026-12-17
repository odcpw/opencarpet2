//! Mutable authored mission state. The package owns all definitions and assets.
use super::*;
use crate::{game_runtime::world_save::encode_world, renderable_map_chain::RenderableMapChains};
use serde::Deserialize;
use sim_definition::{SemanticId, authored_world::AuthoredTerrain, level_definition::EffectKind};
use sim_session::{GameAudioCommand, GameEvent};
use std::collections::BTreeSet;

// Use the same field list for the borrowed writer, owned reader and installation.
// Flight input history and immutable package data are outside this boundary.
macro_rules! saved_mission {
    ($($(#[$attr:meta])* $field:ident: $ty:ty),* $(,)?) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        pub(super) struct StoredMission {
            $($(#[$attr])* $field: $ty,)*
            predicted: Position,
            terrain: Option<AuthoredTerrain>,
        }

        #[derive(Serialize)]
        struct MissionRef<'a> {
            $($(#[$attr])* $field: &'a $ty,)*
            predicted: Position,
            terrain: Option<&'a AuthoredTerrain>,
        }

        pub(super) fn encode(mission: &AuthoredMission) -> Result<Vec<u8>, String> {
            encode_world(&MissionRef {
                $($field: &mission.$field,)*
                predicted: mission.predicted.get(),
                terrain: (mission.effect_terrain_revision != 0).then_some(&mission.world.terrain),
            })
        }

        impl StoredMission {
            pub(super) fn install(self, mission: &mut AuthoredMission) -> Result<(), String> {
                self.validate(mission)?;
                $(mission.$field = self.$field;)*
                mission.predicted.set(self.predicted);
                if let Some(terrain) = self.terrain {
                    mission.world.terrain = terrain;
                    mission.presentation.refresh_terrain_planes(&mission.world.terrain);
                }
                mission.history.clear();
                Ok(())
            }
        }
    };
}

// Snapshots written before this field used the old grouped census.
fn legacy_grouped_flying_census() -> bool {
    true
}

saved_mission! {
    #[serde(default, skip_serializing_if = "crate::debug_cheats::DebugCheats::is_default")]
    debug_cheats: crate::debug_cheats::DebugCheats,
    flight: FlightState,
    context: FlightContext,
    goats: GoatFamily,
    bees: bees::Bees,
    archers: archers::Archers,
    fireflies: fireflies::Fireflies,
    houses: house::Houses,
    dragons: dragons::Dragons,
    credited_firefly_kills: u32,
    credited_dragon_kills: u32,
    skeletons: skeletons::Skeletons,
    #[serde(default, skip_serializing_if = "cave_creatures::CaveCreatures::is_uninitialized")]
    cave_creatures: cave_creatures::CaveCreatures,
    skeleton_rng_active: bool,
    source_global_rng: u32,
    archer_rng_active: bool,
    legacy_initial_pickup_phase: bool,
    legacy_deferred_reclaim: bool,
    legacy_missing_death_burst: bool,
    legacy_missing_fireball_impact: bool,
    #[serde(default = "legacy_grouped_flying_census")]
    legacy_grouped_flying_census: bool,
    fireball_impacts: Vec<FireballImpact>,
    effect_terrain_rng: u16,
    effect_terrain_revision: u64,
    effect_terrain_digest: [u8; 32],
    activated_groups: BTreeSet<SemanticId>,
    unspawned_objective_targets: BTreeSet<LevelEntityId>,
    player_life: i32,
    recovery: recovery::Recovery,
    player_damage: i32,
    player_attacker: u16,
    last_attacker: u16,
    map_chains: RenderableMapChains,
    slots: SlotArena<Actor>,
    live: BTreeMap<u16, SlotHandle>,
    mana: i32,
    loadout: loadout::AuthoredLoadout,
    objective: usize,
    receipt: [u8; 32],
    events: Vec<GameEvent>,
    audio: BTreeMap<u64, GameAudioCommand>,
}

impl StoredMission {
    fn validate(&self, admitted: &AuthoredMission) -> Result<(), String> {
        if !self.cave_creatures.is_uninitialized()
            && admitted.package.environment != EnvironmentProfile::Cave
        {
            return Err("saved Cave creature state requires Cave terrain".into());
        }
        let level = admitted
            .definition
            .level_definition()
            .ok_or("authored level is missing")?;
        if self.flight.entity_index != PLAYER
            || self.objective > level.objectives().len()
            || self.activated_groups.iter().any(|id| {
                !admitted
                    .world
                    .activation_groups
                    .iter()
                    .any(|group| &group.id == id)
            })
            || !self
                .unspawned_objective_targets
                .is_subset(&admitted.unspawned_objective_targets)
        {
            return Err("saved player or objective state differs from the admitted level".into());
        }
        if !self.debug_cheats.sticky_cheated { self.loadout.validate_saved(&admitted.loadout)?; }
        self.validate_slots()?;
        let mut active_portals = 0;
        for (&slot, &handle) in &self.live {
            if let Some(Actor::SecretPortal(portal)) = self.slots.get(handle) {
                if admitted.world.secret_portals.get(&portal.id) != Some(&portal.destination)
                    || portal.sequence.phase > 12
                    || (portal.sequence.active && portal.sequence.complete)
                    || ((portal.sequence.active || portal.sequence.complete)
                        && (portal.sequence.portal_entity_index != slot || portal.sequence.trigger_entity_index != slot))
                    || (portal.sequence.complete && portal.sequence.result_code != 26)
                {
                    return Err("saved secret portal differs from its admitted binding or sequence".into());
                }
                active_portals += usize::from(portal.sequence.active || portal.sequence.complete);
            }
        }
        if active_portals > 1 {
            return Err("saved mission contains multiple secret transitions".into());
        }
        self.validate_terrain(&admitted.world.terrain)?;
        if self
            .events
            .iter()
            .enumerate()
            .any(|(i, event)| event.sequence != i as u64 + 1)
            || self.audio.iter().any(|(&sequence, audio)| {
                sequence
                    .checked_sub(1)
                    .and_then(|i| self.events.get(i as usize))
                    .is_none_or(|event| {
                        audio.event_sequence != sequence
                            || event.state_hash != audio.state_hash
                            || event.asset.as_ref() != Some(&audio.asset)
                            || event.actor != audio.actor
                            || event.participant != audio.participant
                    })
            })
        {
            return Err("saved event and audio sequences differ".into());
        }
        Ok(())
    }

    fn validate_slots(&self) -> Result<(), String> {
        let range = 2..=MAX_ACTORS;
        let free = self.slots.free_slots();
        if free.len() + self.live.len() != usize::from(MAX_ACTORS - 1)
            || self.slots.values.len() != self.live.len()
            || self
                .slots
                .slot_generations
                .keys()
                .any(|slot| !range.contains(slot))
            || free
                .iter()
                .any(|slot| !range.contains(slot) || self.slots.values.contains_key(slot))
            || self.live.iter().any(|(&slot, &handle)| {
                slot != handle.slot
                    || !range.contains(&slot)
                    || !self.slots.slot_generations.contains_key(&slot)
                    || self.slots.get(handle).is_none_or(|actor| match actor {
                        Actor::Goat(_) => !self
                            .goats
                            .goats()
                            .iter()
                            .any(|goat| goat.entity_index == slot),
                        Actor::Bee(_) => !self.bees.0.contains_key(&slot),
                        Actor::Archer(_) => !self.archers.0.contains_key(&slot),
                        Actor::Firefly(_) => !self.fireflies.rows.contains_key(&slot),
                        Actor::Dragon(_) => !self.dragons.roots.contains_key(&slot),
                        Actor::DragonPart(_) => !self.dragons.parts.contains_key(&slot),
                        Actor::Skeleton(_) => !self.skeletons.0.contains_key(&slot),
                        Actor::CaveCreature(_) => self.cave_creatures.rows.get(&slot)
                            .is_none_or(|row| row.slot != slot || row.generation != handle.generation),
                        Actor::House(_) => !self.houses.rows.contains_key(&slot),
                        Actor::Effect(kind, _, _) => {
                            !matches!(kind, EffectKind::Impact | EffectKind::RadialExplosion)
                        }
                        _ => false,
                    })
            })
            || self.cave_creatures.rows.keys().any(|slot| {
                !self.live.get(slot).is_some_and(|handle|
                    matches!(self.slots.get(*handle), Some(Actor::CaveCreature(_)))
                )
            })
            || self
                .map_chains
                .linked_entity_indices()
                .into_iter()
                .any(|slot| slot != PLAYER && !self.live.contains_key(&slot))
            || self
                .fireball_impacts
                .iter()
                .any(|impact| impact.remaining == 0 || !range.contains(&impact.actor.slot))
        {
            return Err("saved actor slots, family state or map links are inconsistent".into());
        }
        Ok(())
    }

    fn validate_terrain(&self, admitted: &AuthoredTerrain) -> Result<(), String> {
        match &self.terrain {
            None if self.effect_terrain_revision == 0 && self.effect_terrain_digest == [0; 32] => {
                Ok(())
            }
            Some(terrain)
                if self.effect_terrain_revision != 0
                    && terrain.ground.len() == admitted.ground.len()
                    && terrain.material.len() == admitted.material.len()
                    && terrain.water == admitted.water
                    && terrain.ceiling.as_ref().map(|plane| plane.len())
                        == admitted.ceiling.as_ref().map(|plane| plane.len())
                    && [&terrain.shade, &terrain.angles]
                        .into_iter()
                        .flatten()
                        .all(|plane| plane.len() == admitted.ground.len())
                    && effects::terrain_digest(terrain) == self.effect_terrain_digest =>
            {
                Ok(())
            }
            _ => Err("saved terrain planes or digest differ from the admitted level".into()),
        }
    }
}
