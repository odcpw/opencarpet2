//! A game-session backend constructed exclusively from an authored package.
use sim_definition::SemanticAudioEvent;
pub mod combinators;
pub mod procedural;
mod archers;
mod area_damage;
mod bees;
mod cave_creatures;
mod delivery;
mod dragon_schedule;
mod dragons;
mod effects;
mod debug;
mod fireball;
mod fireflies;
mod firefly_children;
mod firefly_shots;
mod house;
mod impact_terrain;
mod loadout;
mod pickup;
mod portal;
mod presentation;
mod recovery;
mod replay;
mod resolver;
mod scenery;
mod semantic_input;
// Preserve the pre-existing package discovery API for downstream games.
pub use crate::game_packages::{PackageSetKind, has_authored_manifest, package_set_kind};
#[cfg(feature = "mc2")]
pub use crate::game_packages::package_set_kind_strict;
pub use replay::AuthoredSaveKind;
pub use resolver::AuthoredRuntimePackageResolver;
pub use semantic_input::semantic_player_command;
mod session;
mod skeletons;
mod spatial;
mod spawning;
mod state_receipt;
mod support;
mod switch;
mod terrain;
mod world_save;
mod world_state;
pub use world_save::{AUTHORED_WORLD_SAVE_CONTRACT, MAX_AUTHORED_WORLD_SAVE_BYTES};
use self::{fireball::Fireball, terrain::WorldTerrain};
use crate::{
    FlightContext, FlightProfile, FlightState, FlightTuning, FlightWorld, PlayerCommand,
    Position,
    combat::collision::positions_within_xy,
    game_definition::DefinitionFlightBinding,
    goat::{GoatBehaviorConfig, GoatFamily, GoatPlayerTarget},
    slot_arena::{SlotArena, SlotHandle},
};
use serde::Serialize;
pub use session::AuthoredWorldAdapter;
use sha2::{Digest, Sha256};
use sim_definition::{
    GameDefinition,
    authored_world::{AuthoredPresentation, AuthoredWorldPackage, EnvironmentProfile},
    level_definition::{
        CreatureKind, LevelEntityId, LevelEntityKind, ObjectiveCondition,
        SceneryKind, SpellKind, TilePosition,
    },
};
use std::{cell::Cell, collections::BTreeMap, sync::Arc};

const PLAYER: u16 = 1;
const MAX_ACTORS: u16 = 4096;

/// Presentation-only remnant of a terminal Fireball. It never occupies a
/// gameplay slot or participates in collision or authoritative state.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct FireballImpact {
    actor: SlotHandle,
    position: Position,
    yaw: i16,
    pitch: i16,
    remaining: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum EffectOrigin {
    CreatureDeath,
    SummonExpiry,
    CreatureShot(firefly_shots::Shooter),
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
enum Actor {
    Goat(LevelEntityId),
    Bee(LevelEntityId),
    Archer(LevelEntityId),
    Firefly(LevelEntityId),
    Dragon(LevelEntityId),
    DragonPart(LevelEntityId),
    CreatureShot(firefly_shots::CreatureShot),
    FireflySplash(firefly_shots::FireflySplash),
    SummonExpiryVisual(Box<crate::native_world::EntitySnapshot>),
    Skeleton(Option<LevelEntityId>),
    SkeletonArrow(crate::native_world::ArcherProjectile),
    ArcherArrow(crate::native_world::ArcherProjectile),
    AreaEntry(switch::AreaEntry),
    SecretPortal(portal::SecretPortal),
    Effect(
        crate::level_definition::EffectKind,
        Box<crate::native_world::EntitySnapshot>,
        EffectOrigin,
    ),
    Stone(scenery::Stone),
    House(LevelEntityId),
    FireballPickup(pickup::FireballPickup),
    ManaSphere(Option<LevelEntityId>, crate::world::mana::ManaSphere),
    Fireball(Fireball),
    CaveCreature(LevelEntityId),
}

#[derive(Clone, Debug, Serialize)]
pub struct AuthoredMissionSnapshot {
    pub tick: u64,
    pub pose: sim_session::PlayerPose,
    pub mana: i32,
    pub remaining_goats: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credited_firefly_kills: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credited_dragon_kills: Option<u32>,
    pub objective_index: usize,
    pub completed: bool,
    pub state_hash: u64,
}

#[derive(Debug)]
pub struct AuthoredMission {
    debug_cheats: crate::debug_cheats::DebugCheats,
    debug_history: Vec<(usize, sim_session::console::DebugCommand)>,
    package: Arc<AuthoredWorldPackage>,
    definition: GameDefinition,
    world: sim_definition::authored_world::EffectiveAuthoredWorld,
    flight: FlightState,
    tuning: FlightTuning,
    context: FlightContext,
    profile: FlightProfile,
    predicted: Cell<Position>,
    presentation: presentation::Presentation,
    bound_presentation: AuthoredPresentation,
    goats: GoatFamily,
    bees: bees::Bees,
    archers: archers::Archers,
    fireflies: fireflies::Fireflies,
    houses: house::Houses,
    dragons: dragons::Dragons,
    credited_firefly_kills: u32,
    credited_dragon_kills: u32,
    skeletons: skeletons::Skeletons,
    cave_creatures: cave_creatures::CaveCreatures,
    skeleton_rng_active: bool,
    source_global_rng: u32,
    archer_rng_active: bool,
    legacy_initial_pickup_phase: bool,
    legacy_deferred_reclaim: bool,
    legacy_missing_death_burst: bool,
    legacy_missing_fireball_impact: bool,
    legacy_grouped_flying_census: bool,
    fireball_impacts: Vec<FireballImpact>,
    effect_terrain_rng: u16,
    effect_terrain_revision: u64,
    effect_terrain_digest: [u8; 32],
    activated_groups: std::collections::BTreeSet<sim_definition::SemanticId>,
    unspawned_objective_targets: std::collections::BTreeSet<LevelEntityId>,
    player_life: i32,
    recovery: recovery::Recovery,
    player_damage: i32,
    player_attacker: u16,
    last_attacker: u16,
    map_chains: crate::renderable_map_chain::RenderableMapChains,
    slots: SlotArena<Actor>,
    live: BTreeMap<u16, SlotHandle>,
    mana: i32,
    loadout: loadout::AuthoredLoadout,
    objective: usize,
    history: Vec<[u8; 10]>,
    receipt: [u8; 32],
    events: Vec<sim_session::GameEvent>,
    audio: BTreeMap<u64, sim_session::GameAudioCommand>,
}

fn tile_point(tile: TilePosition) -> Position {
    Position {
        x: tile.x << 8,
        y: tile.y << 8,
        z: 0,
    }
}

impl AuthoredMission {
    pub fn open(
        definition: &GameDefinition,
        package: Arc<AuthoredWorldPackage>,
    ) -> Result<Self, String> {
        Self::open_with_replay_rules(definition, package, false, false, false, false, false)
    }

    fn open_with_replay_rules(
        definition: &GameDefinition,
        package: Arc<AuthoredWorldPackage>,
        legacy_initial_pickup_phase: bool,
        legacy_deferred_reclaim: bool,
        legacy_missing_death_burst: bool,
        legacy_missing_fireball_impact: bool,
        legacy_grouped_flying_census: bool,
    ) -> Result<Self, String> {
        if definition.package_graph_hash() != package.definition.package_graph_hash() {
            return Err(
                "authored world and active definition have different package graphs".into(),
            );
        }
        let level = definition
            .level_definition()
            .ok_or("authored world lacks a level definition")?;
        if level.objectives().is_empty()
            || level.objectives().len() > sim_session::MAX_OBJECTIVE_STAGES
        {
            return Err("authored world requires a bounded, nonempty objective sequence".into());
        }
        let speed_id =
            sim_definition::SemanticId::parse(crate::game_definition::PLAYER_MAX_FORWARD_SPEED_ID)
                .map_err(|e| e.to_string())?;
        let acceleration_id = sim_definition::SemanticId::parse(
            crate::game_definition::PLAYER_FORWARD_ACCELERATION_ID,
        )
        .map_err(|e| e.to_string())?;
        let tuning = match (
            definition.value(&speed_id),
            definition.value(&acceleration_id),
        ) {
            (None, None) => FlightTuning::CLASSIC,
            _ => DefinitionFlightBinding::from_definition(definition)
                .map_err(|e| e.to_string())?
                .tuning(),
        };
        let effective = package
            .effective_world(definition)
            .map_err(|e| e.to_string())?;
        let mut unspawned_objective_targets: std::collections::BTreeSet<_> = level
            .objectives()
            .iter()
            .filter_map(|stage| {
                let ObjectiveCondition::TargetDeath(target) = stage.condition() else {
                    return None;
                };
                effective
                    .activation_groups
                    .iter()
                    .any(|group| group.members.contains(&target))
                    .then_some(target)
            })
            .collect();
        // Group births count toward their family objective until their
        // constructor actually obtains a slot.
        for group in &effective.activation_groups {
            for id in &group.members {
                if effective.player_summons.contains(id) {
                    continue;
                }
                let Some(LevelEntityKind::Creature(kind)) =
                    level.entity(id).map(|entity| entity.kind()) else { continue; };
                if legacy_grouped_flying_census
                    && matches!(kind, CreatureKind::Firefly | CreatureKind::Dragon)
                {
                    continue;
                }
                if level.objectives().iter().any(|stage| {
                    stage.condition() == ObjectiveCondition::NoLivingCreatures(kind)
                }) {
                    unspawned_objective_targets.insert(id.clone());
                }
            }
        }
        let start = effective.player_start;
        let flight = FlightState {
            entity_index: PLAYER,
            position: Position {
                x: start.x,
                y: start.y,
                z: start.z,
            },
            yaw: start.yaw,
            display_pitch: start.pitch,
            effective_pitch: start.pitch,
            ..FlightState::default()
        };
        let predicted = Cell::new(flight.position);
        let world = WorldTerrain {
            planes: &effective.terrain,
            predicted: &predicted,
        };
        let profile = if package.environment == EnvironmentProfile::Cave {
            FlightProfile::CAVE
        } else {
            FlightProfile::OUTDOOR
        };
        let mut bees = bees::Bees::default();
        let mut archers = archers::Archers::default();
        let mut fireflies = fireflies::Fireflies::default();
        let mut dragons = dragons::Dragons::default();
        let mut houses = house::Houses::default();
        let mut skeletons = skeletons::Skeletons::default();
        let mut cave_creatures = cave_creatures::CaveCreatures::default();
        let mut goats = GoatFamily::empty(&[], flight.position, GoatBehaviorConfig::LEVEL_ONE);
        let mut slots = SlotArena::from_free_stack((2..=MAX_ACTORS).rev().collect())
            .expect("consecutive actor slots");
        let mut live = BTreeMap::new();
        let mut map_chains =
            crate::renderable_map_chain::RenderableMapChains::with_max_slot(MAX_ACTORS);
        spatial::link(&mut map_chains, PLAYER, flight.position);
        {
            let mut spawn = spawning::SpawnContext {
                world: &world,
                effective: &effective,
                slots: &mut slots,
                live: &mut live,
                map: &mut map_chains,
                goats: &mut goats,
                bees: &mut bees,
                archers: &mut archers,
                fireflies: &mut fireflies,
                houses: &mut houses,
                dragons: &mut dragons,
                skeletons: &mut skeletons,
                cave_creatures: &mut cave_creatures,
                global_rng: 0,
                legacy_initial_pickup_phase,
            };
            for entity in level.entities() {
                if effective
                    .activation_groups
                    .iter()
                    .any(|group| group.members.contains(entity.id()))
                {
                    continue;
                }
                spawn.spawn(entity)?.ok_or("authored actor pool full")?;
            }
        }
        let loadout = loadout::AuthoredLoadout::new(definition, &effective.initial_loadout)?;
        let mana = i32::try_from(effective.initial_mana)
            .map_err(|_| "initial mana exceeds gameplay range")?;
        let receipt = state_receipt::initial(
            level,
            &effective,
            package.environment,
            tuning,
            loadout.fireball_tier_and_price(),
        );
        let bound_presentation = package
            .effective_presentation(definition)
            .map_err(|error| error.to_string())?;
        let presentation =
            presentation::Presentation::new(&package, &effective.terrain, &bound_presentation);
        Ok(Self {
            bound_presentation,
            presentation,
            recovery: recovery::Recovery::default(),
            player_life: effective.player_max_life,
            debug_cheats: Default::default(),
            debug_history: Vec::new(),
            player_damage: 0,
            player_attacker: 0,
            last_attacker: 0,
            world: effective,
            package,
            definition: definition.clone(),
            flight,
            tuning,
            context: FlightContext::default(),
            predicted,
            profile,
            goats,
            bees,
            archer_rng_active: !archers.0.is_empty(),
            skeleton_rng_active: !skeletons.0.is_empty(),
            skeletons,
            cave_creatures,
            archers,
            fireflies,
            houses,
            dragons,
            credited_firefly_kills: 0,
            credited_dragon_kills: 0,
            source_global_rng: 0,
            legacy_initial_pickup_phase,
            legacy_deferred_reclaim,
            legacy_missing_death_burst,
            legacy_missing_fireball_impact,
            legacy_grouped_flying_census,
            fireball_impacts: Vec::new(),
            effect_terrain_rng: 0,
            effect_terrain_revision: 0,
            effect_terrain_digest: [0; 32],
            activated_groups: Default::default(),
            unspawned_objective_targets,
            map_chains,
            slots,
            live,
            mana,
            loadout,
            objective: 0,
            history: vec![],
            receipt,
            events: vec![],
            audio: BTreeMap::new(),
        })
    }

    pub fn input_history(&self) -> &[[u8; 10]] {
        &self.history
    }
    pub fn receipt(&self) -> &[u8; 32] {
        &self.receipt
    }
    pub fn has_audio_event(&self, sequence: u64) -> bool {
        self.audio.contains_key(&sequence)
    }

    /// Ordered public event and audio receipts for a versioned saved input stream.
    pub fn journal_receipt(&self) -> [u8; 32] {
        let mut digest = Sha256::new();
        digest.update(b"authored-world-journal/v1\0");
        for bytes in [
            serde_json::to_vec(&self.events).expect("ordered game events serialize"),
            serde_json::to_vec(&self.audio).expect("ordered audio commands serialize"),
        ] {
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
        digest.finalize().into()
    }

    fn remaining_goats(&self) -> usize {
        self.goats
            .goats()
            .iter()
            .filter(|g| g.active && g.life >= 0)
            .count() + self.pending_creatures(CreatureKind::Goat)
    }
    fn pending_creatures(&self, kind: CreatureKind) -> usize {
        self.definition.level_definition().into_iter().flat_map(|level| {
            self.unspawned_objective_targets.iter().filter(move |id| {
                level.entity(id).is_some_and(|row| row.kind() == LevelEntityKind::Creature(kind))
            })
        }).count()
    }
    fn state_hash(&self) -> u64 {
        u64::from_le_bytes(self.receipt[..8].try_into().expect("digest prefix"))
    }

    /// UpdateEntities first reclaims all rows hidden by an earlier pass,
    /// before freezing source lists and admitting any new actor births.
    fn reclaim_hidden_at_source_boundary(&mut self) {
        let hidden = self
            .live
            .values()
            .copied()
            .filter(|&handle| match self.slots.get(handle) {
                Some(Actor::Bee(_)) => self
                    .bees
                    .0
                    .get(&handle.slot)
                    .is_some_and(|row| !row.drawing_enabled),
                Some(Actor::Archer(_)) => self
                    .archers
                    .0
                    .get(&handle.slot)
                    .is_some_and(|row| !row.source.drawing_enabled),
                Some(Actor::Skeleton(_)) => self
                    .skeletons
                    .0
                    .get(&handle.slot)
                    .is_some_and(|row| row.drawing_disabled()),
                Some(Actor::CaveCreature(_)) => self.cave_creatures.hidden(handle.slot),
                Some(Actor::ArcherArrow(row) | Actor::SkeletonArrow(row)) => !row.drawing_enabled,
                Some(Actor::Firefly(_)) => self
                    .fireflies
                    .rows
                    .get(&handle.slot)
                    .is_some_and(|row| !row.source.drawing_enabled),
                Some(Actor::CreatureShot(shot)) => !shot.projectile.active,
                Some(Actor::FireflySplash(splash)) => splash.hidden(),
                Some(Actor::AreaEntry(row)) => row.fired,
                Some(Actor::Effect(_, row, _) | Actor::SummonExpiryVisual(row)) => row.drawing_disabled(),
                Some(Actor::Stone(row)) => row.hidden,
                Some(Actor::Dragon(_)) => self
                    .dragons
                    .roots
                    .get(&handle.slot)
                    .is_some_and(|row| !row.source.drawing_enabled),
                Some(Actor::DragonPart(_)) => self
                    .dragons
                    .parts
                    .get(&handle.slot)
                    .is_some_and(|row| !row.drawing_enabled),
                Some(Actor::House(_)) => self
                    .houses
                    .rows
                    .get(&handle.slot)
                    .is_some_and(|row| !row.source.active),
                _ => false,
            })
            .collect::<Vec<_>>();
        for handle in hidden {
            match self.slots.get(handle) {
                Some(Actor::Bee(_)) => {
                    self.bees.0.remove(&handle.slot);
                }
                Some(Actor::Archer(_)) => {
                    self.archers.0.remove(&handle.slot);
                }
                Some(Actor::Skeleton(_)) => {
                    self.skeletons.0.remove(&handle.slot);
                }
                Some(Actor::CaveCreature(_)) => {
                    self.cave_creatures.rows.remove(&handle.slot);
                }
                Some(Actor::Firefly(_)) => {
                    self.fireflies.rows.remove(&handle.slot);
                }
                Some(Actor::House(_)) => {
                    self.houses.rows.remove(&handle.slot);
                }
                Some(Actor::Dragon(_)) => {
                    self.dragons.roots.remove(&handle.slot);
                }
                Some(Actor::DragonPart(_)) => {
                    self.dragons.parts.remove(&handle.slot);
                }
                _ => {}
            }
            self.map_chains.set_map_entity_unlink(handle.slot);
            self.slots.remove(handle);
            self.live.remove(&handle.slot);
        }
    }

    fn advance(&mut self, command: PlayerCommand) -> Result<(), String> {
        if self.secret_entry_ready() || (self.completed() && !self.secret_exit_active()) {
            return Err("authored mission is already complete".into());
        }
        self.fireball_impacts.retain_mut(|impact| {
            impact.remaining = impact.remaining.saturating_sub(1);
            impact.remaining > 0
        });
        let exiting = self.secret_exit_active();
        let menu_input = if exiting { false } else { self.loadout.apply_menu(command)? };
        if !self.legacy_deferred_reclaim {
            self.reclaim_hidden_at_source_boundary();
        }
        let event_start = self.events.len();
        self.loadout.settle_heal(&mut self.mana);
        if self.debug_cheats.god_mode { self.refill_debug(); }
        crate::combat::actors::consume_damage(
            &mut self.player_life,
            &mut self.player_damage,
            &mut self.player_attacker,
            &mut self.last_attacker,
        );
        let mut movement = if self.player_life >= 0 {
            command
        } else {
            PlayerCommand::default()
        };
        // The authored loadout owns button-to-spell binding. The fixed-point flight path
        // consumes the remaining movement fields, without indexing MC2's spell menu.
        if menu_input {
            movement.opcode = 0;
            movement.argument_1 = 0;
            movement.argument_2 = 0;
        }
        let buttons = if exiting { 0 } else { movement.flags.cast_unsigned() };
        movement.flags = (movement.flags.cast_unsigned() & !0x70).cast_signed();
        let active_portal = self.live.values().copied().find(|handle| matches!(self.slots.get(*handle), Some(Actor::SecretPortal(portal)) if portal.sequence.active));
        if let Some(handle) = active_portal {
            let world = WorldTerrain { planes: &self.world.terrain, predicted: &self.predicted };
            self.flight.tick = self.flight.tick.wrapping_add(1);
            let effects = match self.slots.get_mut(handle) {
                Some(Actor::SecretPortal(portal)) => portal.advance(&world, self.profile, &mut self.flight, &mut self.context),
                _ => Vec::new(),
            };
            for effect in effects {
                if let crate::world::portals::LevelExitEffect::PrepareSound { sound_id, position } = effect {
                    let event = match sound_id {
                        crate::world::portals::EXIT_SWITCH_SOUND => Some(SemanticAudioEvent::SecretPortalEnter),
                        crate::world::portals::EXIT_ACCELERATION_SOUND => Some(SemanticAudioEvent::SecretPortalAccelerate),
                        _ => None,
                    };
                    if let Some(event) = event { self.publish_sound(event, Some(handle), position); }
                }
            }
        } else if self.player_life < 0 {
            self.step_fallen_player(command.opcode == semantic_input::RECOVER_OPCODE);
        } else {
            let world = WorldTerrain {
                planes: &self.world.terrain,
                predicted: &self.predicted,
            };
            crate::step_outer_turn_with_context_and_tuning(
                &mut self.flight,
                movement,
                0,
                self.profile,
                &world,
                &mut self.context,
                self.tuning,
            );
        }
        self.context.events.clear();
        let player = [GoatPlayerTarget {
            entity_index: PLAYER,
            position: self.flight.position,
            control_flags: 0,
        }];
        spatial::link(&mut self.map_chains, PLAYER, self.flight.position);
        for event in self.goats.begin_source_turn(&player) {
            if let crate::goat::GoatStepEvent::Reclaimed { entity_index } = event {
                if let Some(handle) = self.live.remove(&entity_index) {
                    self.map_chains.set_map_entity_unlink(entity_index);
                    self.slots.remove(handle);
                }
            }
        }
        self.bees.begin_turn(self.flight.position);
        self.archers.begin_turn(self.flight.position);
        self.skeletons.begin_turn(self.flight.position);
        let frozen_cave_creatures = self.cave_creatures.freeze(self.flight.position);
        let firefly_slots: Vec<_> = self
            .fireflies
            .rows
            .iter()
            .filter_map(|(&slot, row)| row.alive().then_some(slot))
            .collect();
        let player_in_source_list = self.player_life >= 0;
        self.fireflies.begin_turn(self.flight.position);
        self.dragons.begin_turn(self.flight.position);
        let frozen_dragons: Vec<_> = self
            .dragons
            .roots
            .iter()
            .filter(|(_, row)| row.alive())
            .map(|(&slot, _)| slot)
            .collect();
        self.source_global_rng = crate::world::rng::next_rng32(self.source_global_rng);
        if let Some((tier, cost)) = self
            .loadout
            .visit(buttons, self.mana, self.player_life >= 0)
        {
            let shot = Fireball::launch(
                self.flight.position,
                self.flight.yaw,
                self.flight.effective_pitch,
                self.loadout.fireball_power(tier),
            );
            if let Some(handle) = self.slots.allocate(Actor::Fireball(shot)) {
                spatial::link(&mut self.map_chains, handle.slot, self.flight.position);
                self.live.insert(handle.slot, handle);
                if !self.debug_cheats.god_mode { self.mana -= cost; }
                self.loadout.launched(tier);
                self.publish_sound(SemanticAudioEvent::FireballLaunch, None, self.flight.position);
            }
        }
        if self.loadout.visit_heal(buttons, &mut self.player_life, self.world.player_max_life, self.mana) {
            self.publish_sound(SemanticAudioEvent::HealCast, None, self.flight.position);
        }
        let mut retired = Vec::new();
        let mut sounds = Vec::new();
        let mut group_events = Vec::new();
        let mut secret_exit_active = active_portal.is_some();
        let impact_art = !self.legacy_missing_fireball_impact
            && self.bound_presentation.sprites.contains_key(
                &sim_definition::SemanticId::parse(
                    sim_definition::SpellSpriteRole::FireballImpact.as_str(),
                )
                .expect("static slot"),
            );
        let impact_sound = !self.legacy_missing_fireball_impact
            && self.bound_presentation.sounds.contains_key(
                &sim_definition::SemanticId::parse(SemanticAudioEvent::FireballImpact.as_str())
                    .expect("static slot"),
            );
        let mut cursor = 0u16;
        while let Some((&slot, &handle)) = self
            .live
            .range((
                std::ops::Bound::Excluded(cursor),
                std::ops::Bound::Unbounded,
            ))
            .next()
        {
            cursor = slot;
            let mut effect_pending = false;
            let mut expired_summon = None;
            let mut house_pending = false;
            let dragon_visit = if matches!(
                self.slots.get(handle),
                Some(Actor::Dragon(_) | Actor::DragonPart(_))
            ) {
                Some(self.visit_authored_dragon(handle, &frozen_dragons, &player, &mut sounds)?)
            } else {
                None
            };
            {
                let world = WorldTerrain {
                    planes: &self.world.terrain,
                    predicted: &self.predicted,
                };
                let mut burst_request = None;
                let mut dropped_mana = None;
                let mut grounded_sphere = None;
                let mut child_request = None;
                let mut skeleton_child = None;
                let mut firefly_shot = None;
                let mut firefly_collision = None;
                let mut skeleton_prey = None;
                let mut arrow_pulse = None;
                let mut switch_step = None;
                let mut activation = None;
                let is_skeleton_arrow =
                    matches!(self.slots.get(handle), Some(Actor::SkeletonArrow(_)));
                let cave_targets = if matches!(self.slots.get(handle), Some(Actor::CaveCreature(_))) {
                    self.cave_creature_targets()
                } else {
                    Vec::new()
                };
                let arrow_targets = if matches!(
                    self.slots.get(handle),
                    Some(
                        Actor::ArcherArrow(_)
                            | Actor::SkeletonArrow(_)
                            | Actor::Skeleton(_)
                            | Actor::CreatureShot(_)
                    )
                ) {
                    self.archer_collision_targets()
                } else {
                    Vec::new()
                };
                match self.slots.get_mut(handle).expect("live actor handle") {
                    Actor::Goat(_) => {
                        if self.goats.reclaim_source_slot(slot).is_some() {
                            retired.push(handle);
                        } else {
                            for event in self.goats.step_source_slot(slot, &world, &player) {
                                use crate::goat::GoatStepEvent;
                                match event {
                                    GoatStepEvent::Bleat { position, .. } => {
                                        sounds.push((SemanticAudioEvent::GoatBleat, handle, position))
                                    }
                                    GoatStepEvent::ManaConverted { mana, .. } if mana > 0 => {
                                        let goat = self
                                            .goats
                                            .goats()
                                            .iter()
                                            .find(|goat| goat.entity_index == slot)
                                            .expect("live goat");
                                        dropped_mana = Some((goat.position, goat.yaw, mana));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    Actor::Bee(_) => {
                        if !self.bees.0[&slot].drawing_enabled {
                            self.bees.0.remove(&slot);
                            retired.push(handle);
                        } else {
                            let effects = self.bees.visit(
                                slot,
                                &world,
                                self.flight.position,
                                self.player_life,
                            );
                            let bee = &self.bees.0[&slot];
                            if effects.summon_expire_effect {
                                expired_summon = Some(bee.position);
                            }
                            if let Some(sound) = effects.sound {
                                use crate::native_world::creatures::bee::BeeSound;
                                let event = match sound {
                                    BeeSound::Acquire(_) => SemanticAudioEvent::BeeAcquire,
                                    BeeSound::Contact(_) => SemanticAudioEvent::BeeContact,
                                };
                                sounds.push((event, handle, bee.position));
                            }
                            if effects.death_conversion && bee.mana > 0 {
                                dropped_mana = Some((bee.position, bee.yaw, bee.mana));
                            }
                            if let Some(hit) = effects.contact
                                && hit.target == PLAYER
                            {
                                use crate::combat::actors::{DamageMailboxMut, DamageWriter};
                                DamageMailboxMut::new(
                                    &mut self.player_damage,
                                    &mut self.player_attacker,
                                )
                                .submit(
                                    hit.damage,
                                    hit.attacker,
                                    DamageWriter::Contact,
                                );
                            }
                        }
                    }
                    Actor::Archer(_) => {
                        if !self.archers.0[&slot].source.drawing_enabled {
                            self.archers.0.remove(&slot);
                            retired.push(handle);
                        } else {
                            let visit = self
                                .archers
                                .visit(slot, &world, self.flight.position, self.player_life)
                                .ok_or_else(|| {
                                    format!("unsupported authored Archer action at slot {slot}")
                                })?;
                            child_request = visit.effects.child_request;
                            if let Some((position, yaw, mana)) = visit.death
                                && mana > 0
                            {
                                dropped_mana = Some((position, yaw, mana));
                            }
                        }
                    }
                    Actor::Firefly(_) => {
                        let visit = self.fireflies.visit(
                            slot,
                            &world,
                            self.flight.position,
                            self.flight.yaw,
                            self.player_life,
                            player_in_source_list,
                            &firefly_slots,
                        )?;
                        if visit.sound.is_some() {
                            sounds.push((
                                SemanticAudioEvent::FireflyCharge,
                                handle,
                                self.fireflies.rows[&slot].source.position,
                            ));
                        }
                        if let Some(hit) = visit.contact {
                            if hit.target_entity_index == PLAYER {
                                crate::combat::actors::DamageMailboxMut::new(
                                    &mut self.player_damage,
                                    &mut self.player_attacker,
                                )
                                .submit(
                                    i32::from(hit.damage as u16),
                                    hit.attacker_entity_index,
                                    crate::combat::actors::DamageWriter::Contact,
                                );
                            } else {
                                self.fireflies.submit_contact(
                                    hit.target_entity_index,
                                    hit.damage as u16,
                                    hit.attacker_entity_index,
                                );
                            }
                        }
                        firefly_shot = visit.fireball;
                        if visit.kill_credit == Some(PLAYER) && self.player_life >= 0 {
                            self.credited_firefly_kills =
                                self.credited_firefly_kills.wrapping_add(1);
                        }
                        if let Some((position, yaw, mana)) = visit.death {
                            if mana > 0 {
                                dropped_mana = Some((position, yaw, mana));
                            }
                            let row = &self.fireflies.rows[&slot];
                            if visit.death_burst {
                                burst_request = Some((position, row.state.entity_id));
                            }
                        }
                    }
                    Actor::CreatureShot(shot) => {
                        firefly_collision =
                            Some(shot.step(&world, &self.map_chains, &arrow_targets));
                    }
                    Actor::FireflySplash(splash) => {
                        if splash.step().is_some() {
                            sounds.push((SemanticAudioEvent::WaterSplash, handle, splash.position()));
                        }
                    }
                    Actor::Skeleton(_) => {
                        if self.skeletons.0[&slot].drawing_disabled() {
                            self.skeletons.0.remove(&slot);
                            retired.push(handle);
                        } else {
                            let targets = arrow_targets
                                .iter()
                                .map(|entry| skeletons::Target {
                                    slot: entry.target.source_slot,
                                    source_id: entry.target.source_id,
                                    class: entry.target.class,
                                    model: entry.target.model,
                                    position: entry.target.position,
                                    life: if entry.target.source_slot == PLAYER {
                                        self.player_life
                                    } else {
                                        1
                                    },
                                    control_flags: entry.control_flags,
                                    half_width: entry.target.half_width,
                                })
                                .collect::<Vec<_>>();
                            let visit = self.skeletons.visit(slot, &world, &targets)?;
                            skeleton_child = visit.shot;
                            skeleton_prey = visit.prey;
                            if let Some((position, yaw, mana)) = visit.death {
                                if mana > 0 {
                                    dropped_mana = Some((position, yaw, mana));
                                }
                                let source = &self.skeletons.0[&slot];
                                if !self.legacy_missing_death_burst
                                    && source.control_flags & 0x0010_0000 == 0
                                {
                                    burst_request = Some((position, source.source_id));
                                }
                            }
                        }
                    }
                    Actor::CaveCreature(id) => {
                        use crate::combat::actors::DamageWriter;
                        let class3: &[u16] = if player_in_source_list { &[PLAYER] } else { &[] };
                        let policy = self.world.classes.assigned(id)
                            .and_then(sim_definition::authored_class::AuthoredCreatureClass::ground_properties);
                        let visit = self.cave_creatures.visit(
                            slot, &world, &cave_targets, class3, &frozen_cave_creatures, policy,
                        )?;
                        if let Some(position) = visit.sound {
                            sounds.push((SemanticAudioEvent::CaveCreatureAttack, handle, position));
                        }
                        if let Some((target, power, attacker)) = visit.contact {
                            let mut damage = area_damage::Targets {
                                god_mode: self.debug_cheats.god_mode,
                                map: &self.map_chains,
                                targets: &[],
                                player_damage: &mut self.player_damage,
                                player_attacker: &mut self.player_attacker,
                                goats: &mut self.goats,
                                bees: &mut self.bees,
                                archers: &mut self.archers,
                                skeletons: &mut self.skeletons,
                                cave_creatures: &mut self.cave_creatures,
                                fireflies: &mut self.fireflies,
                                houses: &mut self.houses,
                                dragons: &mut self.dragons,
                            };
                            damage.submit(target, power as u16, attacker, DamageWriter::Contact);
                        }
                        if let Some((position, yaw, mana, source_id, burst)) = visit.death {
                            if mana > 0 {
                                dropped_mana = Some((position, yaw, mana));
                            }
                            if burst {
                                burst_request = Some((position, source_id));
                            }
                        }
                    }
                    Actor::ArcherArrow(arrow) | Actor::SkeletonArrow(arrow) => {
                        if !arrow.drawing_enabled {
                            retired.push(handle);
                        } else {
                            let launch_rng = if arrow.action
                                == crate::native_world::creatures::archer::ARCHER_CHILD_ACTION
                                && arrow.control_flags & 2 == 0
                            {
                                self.source_global_rng =
                                    crate::world::rng::next_rng32(self.source_global_rng);
                                Some(self.source_global_rng)
                            } else {
                                None
                            };
                            let effects = archers::visit_arrow(
                                arrow,
                                &world,
                                &self.map_chains,
                                &arrow_targets,
                                Some((5, if is_skeleton_arrow { 9 } else { 4 })),
                                launch_rng,
                            );
                            if effects.launch_sound.is_some() {
                                sounds.push((
                                    if is_skeleton_arrow {
                                        SemanticAudioEvent::SkeletonArrowLaunch
                                    } else {
                                        SemanticAudioEvent::ArcherArrowLaunch
                                    },
                                    handle,
                                    arrow.position,
                                ));
                            }
                            if effects.reflection.is_some() {
                                sounds.push((
                                    if is_skeleton_arrow {
                                        SemanticAudioEvent::SkeletonArrowReflect
                                    } else {
                                        SemanticAudioEvent::ArcherArrowReflect
                                    },
                                    handle,
                                    arrow.position,
                                ));
                            }
                            if let Some(impact) = effects.impact {
                                arrow_pulse = Some((
                                    impact,
                                    arrow.xtype,
                                    arrow.xsubtype,
                                    arrow.collision_half_width,
                                    arrow.collision_vertical_offset,
                                    arrow.collision_half_height,
                                ));
                            }
                        }
                    }
                    Actor::AreaEntry(controller) => {
                        if controller.fired {
                            retired.push(handle);
                        } else {
                            let step = controller.prepare(&world, self.flight.position, PLAYER);
                            if step.publication.is_some() {
                                activation = Some(controller.group.clone());
                            }
                            switch_step = Some(step);
                        }
                    }
                    Actor::SecretPortal(portal) => {
                        if !secret_exit_active {
                            portal.visit(&world, self.flight.position, self.player_life >= 0, slot);
                            secret_exit_active = portal.sequence.active;
                        }
                    }
                    Actor::Effect(_, _, _) => effect_pending = true,
                    Actor::SummonExpiryVisual(row) => {
                        crate::world::effects::summon_expiry::step_visual(row)?;
                    }
                    Actor::House(_) => house_pending = true,
                    Actor::Dragon(_) | Actor::DragonPart(_) => {
                        let visit = dragon_visit.expect("Dragon visited at its source slot");
                        if visit.kill_credit == Some(PLAYER) && self.player_life >= 0 {
                            self.credited_dragon_kills = self.credited_dragon_kills.wrapping_add(1);
                        }
                        if let Some(death) = visit.death {
                            if death.mana > 0 {
                                dropped_mana = Some((death.position, death.yaw, death.mana));
                            }
                            if visit.death_burst {
                                let source_id = self
                                    .dragons
                                    .parts
                                    .get(&slot)
                                    .map_or(slot, |part| part.entity_id);
                                burst_request = Some((death.position, source_id));
                            }
                        }
                    }
                    Actor::Stone(stone) => {
                        if !stone.hidden { stone.visit(&world); }
                    }
                    Actor::FireballPickup(pickup) => {
                        if pickup.visit(
                            &world,
                            self.flight.position,
                            self.player_life >= 0,
                            self.loadout.has_any(),
                        ) && self.loadout.acquire_fireball(0, handle)
                        {
                            sounds.push((SemanticAudioEvent::FireballPickup, handle, self.flight.position));
                        }
                    }
                    Actor::ManaSphere(_, sphere) => {
                        if sphere.advance_free_motion(&world) {
                            grounded_sphere = Some(*sphere);
                        }
                    }
                    Actor::Fireball(shot) => {
                        let targets = fireball::Targets {
                            god_mode: self.debug_cheats.god_mode,
                            goats: &mut self.goats,
                            bees: &mut self.bees,
                            archers: &mut self.archers,
                            skeletons: &mut self.skeletons,
                            cave_creatures: &mut self.cave_creatures,
                            fireflies: &mut self.fireflies,
                            houses: &mut self.houses,
                            dragons: &mut self.dragons,
                        };
                        if shot.advance(&world, targets) {
                            let flight = shot.flight;
                            if impact_art {
                                self.fireball_impacts.push(FireballImpact {
                                    actor: handle,
                                    position: flight.position,
                                    yaw: flight.yaw,
                                    pitch: flight.pitch,
                                    remaining: 8,
                                });
                            }
                            if impact_sound {
                                sounds.push((SemanticAudioEvent::FireballImpact, handle, flight.position));
                            }
                            retired.push(handle);
                        }
                    }
                }
                if firefly_shot.is_some() || firefly_collision.is_some() {
                    let mut children = firefly_children::Children {
                        slots: &mut self.slots,
                        live: &mut self.live,
                        map: &mut self.map_chains,
                        rng: self.source_global_rng,
                    };
                    if let Some(launch) = firefly_shot {
                        let _ = children.launch(launch);
                    }
                    if let Some(outcome) = firefly_collision {
                        children.finish_shot(handle, outcome, &self.bound_presentation);
                    }
                }
                if let Some(group_id) = activation {
                    if self.activated_groups.insert(group_id.clone()) {
                        let group = self
                            .world
                            .activation_groups
                            .iter()
                            .find(|group| group.id == group_id)
                            .ok_or("area-entry group disappeared")?;
                        let level = self
                            .definition
                            .level_definition()
                            .ok_or("authored level disappeared")?;
                        let mut spawn = spawning::SpawnContext {
                            world: &world,
                            effective: &self.world,
                            slots: &mut self.slots,
                            live: &mut self.live,
                            map: &mut self.map_chains,
                            goats: &mut self.goats,
                            bees: &mut self.bees,
                            archers: &mut self.archers,
                            fireflies: &mut self.fireflies,
                            houses: &mut self.houses,
                            dragons: &mut self.dragons,
                            skeletons: &mut self.skeletons,
                            cave_creatures: &mut self.cave_creatures,
                            global_rng: self.source_global_rng,
                            legacy_initial_pickup_phase: false,
                        };
                        for entity in level.entities() {
                            if group.members.contains(entity.id()) && spawn.spawn(entity)?.is_some()
                            {
                                self.unspawned_objective_targets.remove(entity.id());
                                match entity.kind() {
                                    LevelEntityKind::Creature(CreatureKind::Archer) => self.archer_rng_active = true,
                                    LevelEntityKind::Creature(CreatureKind::Skeleton) => self.skeleton_rng_active = true,
                                    _ => {}
                                }
                            }
                        }
                        group_events.push(handle);
                    }
                }
                if let Some(step) = switch_step {
                    if let Some(Actor::AreaEntry(controller)) = self.slots.get_mut(handle) {
                        controller.finish(step);
                    }
                }
                if let Some((impact, xtype, xsubtype, half_width, vertical_offset, half_height)) =
                    arrow_pulse
                {
                    archers::apply_arrow_pulse(
                        impact,
                        xtype,
                        xsubtype,
                        (half_width, vertical_offset, half_height),
                        &self.map_chains,
                        &arrow_targets,
                        &mut self.player_damage,
                        &mut self.player_attacker,
                        &mut self.goats,
                        &mut self.bees,
                        &mut self.archers,
                        &mut self.skeletons,
                        &mut self.cave_creatures,
                        &mut self.fireflies,
                        &mut self.houses,
                        &mut self.dragons,
                    );
                }
                if let Some(request) = child_request {
                    let rng = self.source_global_rng;
                    if let Some(child_handle) = self.slots.allocate_with(|address| {
                        let packet = crate::native_world::creatures::archer::archer_child_packet(
                            address.slot,
                            address.slot.wrapping_add(rng as u16),
                            request,
                            0,
                        );
                        Actor::ArcherArrow(packet.into_runtime(address.generation, false))
                    }) {
                        let position = self
                            .actor_position(child_handle)
                            .expect("new Archer arrow has a position");
                        spatial::link(&mut self.map_chains, child_handle.slot, position);
                        self.live.insert(child_handle.slot, child_handle);
                    }
                }
                if let Some(request) = skeleton_child {
                    let rng = self.source_global_rng;
                    let lift = self.skeletons.0[&slot].array_roll();
                    if let Some(child_handle) = self.slots.allocate_with(|address| {
                        let packet = crate::native_world::creatures::archer::archer_child_packet(
                            address.slot,
                            address.slot.wrapping_add(rng as u16),
                            request,
                            0,
                        );
                        let mut arrow = packet.into_runtime(address.generation, false);
                        arrow.position.z = request.parent_position.z.wrapping_add(lift);
                        arrow.particle_index = 203;
                        arrow.fov = 0;
                        arrow.subspell_index =
                            crate::level_definition::SKELETON_CLASS_PROPERTIES.arrow_damage;
                        arrow.collision_half_width = 128;
                        arrow.collision_vertical_offset = 128;
                        arrow.collision_half_height = 256;
                        arrow.shift_rot_x = arrow.collision_half_width;
                        arrow.shift_rot_y = arrow.collision_half_height;
                        Actor::SkeletonArrow(arrow)
                    }) {
                        let position = self
                            .actor_position(child_handle)
                            .expect("new Skeleton arrow has a position");
                        spatial::link(&mut self.map_chains, child_handle.slot, position);
                        self.live.insert(child_handle.slot, child_handle);
                    }
                }
                if let Some((prey_slot, inherit)) = skeleton_prey {
                    // Source conversion hides the old creature before NewEvent.
                    if let Some(prey) = self.archers.0.get_mut(&prey_slot) {
                        let point = prey.source.position;
                        prey.source.drawing_enabled = false;
                        self.map_chains.set_map_entity_unlink(prey_slot);
                        if let Some(child_handle) = self.slots.allocate(Actor::Skeleton(None)) {
                            let mut position = point;
                            position.z = world.ground_height(position);
                            self.skeletons.insert(
                                child_handle.slot,
                                position,
                                crate::level_definition::SKELETON_CLASS_PROPERTIES.max_life,
                                self.source_global_rng,
                            )?;
                            if crate::native_world::campaign_shared_families::skeleton_placement_blocked(
                            &world,
                            position,
                            u32::MAX,
                            0,
                        ) {
                            self.skeletons.0.remove(&child_handle.slot);
                            self.slots.remove(child_handle);
                        } else {
                            if inherit {
                                let owner = self.skeletons.0[&slot].source_id;
                                let child = self
                                    .skeletons
                                    .0
                                    .get_mut(&child_handle.slot)
                                    .expect("converted Skeleton");
                                child.source_id = owner;
                                child.record[30..32].copy_from_slice(&owner.to_le_bytes());
                            }
                            self.skeleton_rng_active = true;
                            spatial::link(&mut self.map_chains, child_handle.slot, position);
                            self.live.insert(child_handle.slot, child_handle);
                        }
                        }
                    }
                }
                if retired.last() == Some(&handle) {
                    self.map_chains.set_map_entity_unlink(slot);
                } else if let Some(position) = self.actor_position(handle) {
                    spatial::link(&mut self.map_chains, slot, position);
                } else {
                    self.map_chains.set_map_entity_unlink(slot);
                }
                if let Some(sphere) = grounded_sphere {
                    spatial::merge_grounded(
                        &mut self.map_chains,
                        &mut self.slots,
                        &mut self.live,
                        handle,
                        sphere,
                        self.world.player_mana_capacity,
                    );
                }
                if let Some(Actor::ManaSphere(_, sphere)) = self.slots.get_mut(handle) {
                    use crate::world::mana::{MANA_SPHERE_NEUTRAL_RENDER_BASE, MANA_SPHERE_PLAYER_ONE_RENDER_BASE};
                    sphere.apply_particle_color(if sphere.player_entity_index == PLAYER {
                        MANA_SPHERE_PLAYER_ONE_RENDER_BASE
                    } else {
                        MANA_SPHERE_NEUTRAL_RENDER_BASE
                    });
                }
                if let Some((position, yaw, mana)) = dropped_mana {
                    let global_rng = self.source_global_rng;
                    let legacy = self.legacy_missing_death_burst;
                    let spawned = self.slots.allocate_with(|address| {
                        let seed = address.slot.wrapping_add(if legacy {
                            address.generation as u16
                        } else {
                            global_rng as u16
                        });
                        Actor::ManaSphere(
                            None,
                            crate::native_world::mana_sphere::from_death(
                                address.slot,
                                seed,
                                position,
                                yaw,
                                mana,
                                0,
                                &world,
                            ),
                        )
                    });
                    if let Some(handle) = spawned {
                        spatial::link(&mut self.map_chains, handle.slot, position);
                        self.live.insert(handle.slot, handle);
                    }
                }
                if let Some((position, owner)) = burst_request {
                    let rng = self.source_global_rng;
                    if let Some(child) = self.slots.allocate_with(|address| {
                        let seed = address.slot.wrapping_add(rng as u16);
                        Actor::Effect(
                            crate::level_definition::EffectKind::RadialExplosion,
                            Box::new(effects::construct(
                                address.slot,
                                seed,
                                position,
                                crate::level_definition::EffectKind::RadialExplosion,
                                owner,
                                0,
                            )),
                            EffectOrigin::CreatureDeath,
                        )
                    }) {
                        spatial::link(&mut self.map_chains, child.slot, position);
                        self.live.insert(child.slot, child);
                    }
                }
            } // release the immutable terrain view before source effect mutation
            if let Some(position) = expired_summon {
                self.spawn_summon_expiry(position);
            }
            if effect_pending {
                self.visit_authored_effect(handle, &mut sounds)?;
            }
            if house_pending {
                if self.visit_authored_house(slot)? {
                    self.map_chains.set_map_entity_unlink(slot);
                    retired.push(handle);
                }
            }
        }
        for handle in retired {
            self.slots.remove(handle);
            self.live.remove(&handle.slot);
        }
        self.goats.finish_source_turn();
        for handle in group_events {
            self.publish_activation(handle);
        }
        for (event, handle, position) in sounds {
            self.publish_sound(event, Some(handle), position);
        }
        self.step_objective();
        self.history.push(command.to_bytes());
        if self.debug_cheats.god_mode { self.refill_debug(); }
        self.update_receipt(command);
        let state_hash = self.state_hash();
        for event in &mut self.events[event_start..] {
            event.state_hash = state_hash;
            if let Some(command) = self.audio.get_mut(&event.sequence) {
                command.state_hash = state_hash;
            }
        }
        Ok(())
    }

    fn step_objective(&mut self) {
        let stages = self
            .definition
            .level_definition()
            .expect("validated authored level")
            .objectives();
        let Some(stage) = stages.get(self.objective) else {
            return;
        };
        let done = match stage.condition() {
            ObjectiveCondition::ReachLocation(p) => {
                positions_within_xy(self.flight.position, tile_point(p), 256)
            }
            ObjectiveCondition::OwnedTargetAtLocation { target, location } => {
                delivery::at_destination(&target, location, self.live.values().copied(),
                    &self.slots, &self.bees)
            }
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Goat) => {
                self.remaining_goats() == 0
            }
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Archer) => !self
                .archers
                .0
                .values()
                .any(|a| a.source.active && a.source.life >= 0)
                && self.pending_creatures(CreatureKind::Archer) == 0,
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Dragon) => {
                self.dragons.roots.is_empty()
                    && self.dragons.parts.is_empty()
                    && (self.legacy_grouped_flying_census
                        || self.pending_creatures(CreatureKind::Dragon) == 0)
            }
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Firefly) => {
                // The source death callback produces mana and a burst before the
                // following pass releases the actor and satisfies this objective.
                self.fireflies.rows.is_empty()
                    && (self.legacy_grouped_flying_census
                        || self.pending_creatures(CreatureKind::Firefly) == 0)
            }
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Skeleton) => !self
                .skeletons
                .0
                .values()
                .any(|s| s.active && s.life >= 0 && !s.drawing_disabled())
                && self.pending_creatures(CreatureKind::Skeleton) == 0,
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Bee) => {
                !self.bees.0.values().any(|b| b.active && b.life >= 0)
                    && self.pending_creatures(CreatureKind::Bee) == 0
            }
            ObjectiveCondition::NoLivingCreatures(CreatureKind::Creature24) => {
                self.cave_creatures.rows.is_empty()
                    && self.pending_creatures(CreatureKind::Creature24) == 0
            }
            ObjectiveCondition::TargetDeath(id) => {
                // A named target binds only after its constructor obtains a slot.
                !self.unspawned_objective_targets.contains(&id)
                    && !self
                        .live
                        .iter()
                        .any(|(&slot, &handle)| match self.slots.get(handle) {
                            Some(Actor::Goat(current)) if *current == id => self
                                .goats
                                .goats()
                                .iter()
                                .any(|g| g.entity_index == slot && g.life >= 0 && g.active),
                            Some(Actor::Bee(current)) if *current == id => self
                                .bees
                                .0
                                .get(&slot)
                                .is_some_and(|b| b.active && b.life >= 0),
                            Some(Actor::Dragon(current)) if *current == id => {
                                self.dragons.roots.contains_key(&slot)
                            }
                            Some(Actor::DragonPart(current)) if *current == id => {
                                self.dragons.parts.contains_key(&slot)
                            }
                            Some(Actor::Firefly(current)) if *current == id => {
                                self.fireflies.rows.contains_key(&slot)
                            }
                            Some(Actor::House(current)) if *current == id => {
                                self.houses.rows.contains_key(&slot)
                            }
                            Some(Actor::Skeleton(Some(current))) if *current == id => {
                                self.skeletons.0.get(&slot).is_some_and(|s| {
                                    s.active && s.life >= 0 && !s.drawing_disabled()
                                })
                            }
                            Some(Actor::CaveCreature(current)) if *current == id => {
                                self.cave_creatures.rows.contains_key(&slot)
                            }
                            Some(Actor::Archer(current)) if *current == id => self
                                .archers
                                .0
                                .get(&slot)
                                .is_some_and(|a| a.source.active && a.source.life >= 0),
                            _ => false,
                        })
            }
            _ => unreachable!("constructor validates authored objectives"),
        };
        if done {
            self.objective += 1;
        }
    }

    fn completed(&self) -> bool {
        let stages = self
            .definition
            .level_definition()
            .expect("validated authored level")
            .objectives();
        self.objective == stages.len()
    }

    fn secret_exit_active(&self) -> bool {
        self.live.values().any(|handle| matches!(self.slots.get(*handle), Some(Actor::SecretPortal(portal)) if portal.sequence.active))
    }

    fn secret_entry_ready(&self) -> bool {
        self.secret_destination().is_some()
    }

    fn secret_destination(&self) -> Option<&sim_definition::runtime_flow::SemanticLevelId> {
        self.live.values().find_map(|handle| match self.slots.get(*handle) {
            Some(Actor::SecretPortal(portal)) if portal.sequence.complete && portal.sequence.result_code == 26 => Some(&portal.destination),
            _ => None,
        })
    }

    fn update_receipt(&mut self, command: PlayerCommand) {
        let mut digest = Sha256::new();
        digest.update(self.receipt);
        digest.update(command.to_bytes());
        digest.update(crate::conformance_hash_v2(&self.flight, &self.context).to_le_bytes());
        digest.update(self.mana.to_le_bytes());
        digest.update(self.player_life.to_le_bytes());
        digest.update(self.recovery.velocity.to_le_bytes());
        digest.update(self.recovery.grounded_visits.to_le_bytes());
        digest.update(self.player_damage.to_le_bytes());
        digest.update(self.player_attacker.to_le_bytes());
        digest.update(self.last_attacker.to_le_bytes());
        self.fireflies.hash(&mut digest, self.source_global_rng);
        self.houses.hash(&mut digest, self.source_global_rng);
        self.dragons.hash(&mut digest, self.source_global_rng);
        self.cave_creatures.hash(&mut digest);
        if self.credited_dragon_kills != 0 {
            digest.update(b"authored-dragon-player-kills/v1");
            digest.update(self.credited_dragon_kills.to_le_bytes());
        }
        if self.credited_firefly_kills != 0 {
            digest.update(b"authored-firefly-player-kills/v1");
            digest.update(self.credited_firefly_kills.to_le_bytes());
        }
        if self.archer_rng_active {
            digest.update(b"authored-archer/v1");
            digest.update(self.source_global_rng.to_le_bytes());
            self.archers.hash_source_state(&mut digest);
        }
        if self.skeleton_rng_active {
            digest.update(b"authored-skeleton/v1");
            digest.update(self.source_global_rng.to_le_bytes());
            self.skeletons.hash(&mut digest);
        }
        if self.effect_terrain_revision != 0 {
            digest.update(b"authored-impact-terrain/v1");
            digest.update(self.effect_terrain_revision.to_le_bytes());
            digest.update(self.effect_terrain_rng.to_le_bytes());
            digest.update(self.effect_terrain_digest);
        }
        for bee in self.bees.0.values() {
            bee.hash_owned_relations(&mut digest);
            if !self.world.player_summons.is_empty() {
                digest.update(bee.parent_entity_index.to_le_bytes());
                digest.update([bee.stage_var2]);
            }
            digest.update(bee.source_entity_index.to_le_bytes());
            digest.update(bee.life.to_le_bytes());
            digest.update(bee.position.x.to_le_bytes());
            digest.update(bee.position.y.to_le_bytes());
            digest.update(bee.position.z.to_le_bytes());
            digest.update(bee.entity_rng.to_le_bytes());
            digest.update(bee.pending_damage.to_le_bytes());
            digest.update(bee.pending_attacker_entity_index.to_le_bytes());
            digest.update(bee.actual_speed.to_le_bytes());
            digest.update(bee.yaw.to_le_bytes());
            digest.update(bee.roll.to_le_bytes());
            digest.update([bee.action, bee.phase, u8::from(bee.drawing_enabled)]);
        }
        if !self.world.activation_groups.is_empty() {
            digest.update(b"authored-activation-groups/v1");
            for id in &self.activated_groups {
                digest.update((id.as_str().len() as u64).to_le_bytes());
                digest.update(id.as_str().as_bytes());
            }
        }
        if !self.unspawned_objective_targets.is_empty() {
            digest.update(b"unspawned-objective-targets/v1");
            for target in &self.unspawned_objective_targets {
                digest.update((target.as_str().len() as u64).to_le_bytes());
                digest.update(target.as_str().as_bytes());
            }
        }
        self.loadout.update_hash(&mut digest);
        digest.update((self.objective as u64).to_le_bytes());
        self.goats.hash_actor_state(&mut digest);
        digest.update(self.predicted.get().x.to_le_bytes());
        digest.update(self.predicted.get().y.to_le_bytes());
        digest.update(self.predicted.get().z.to_le_bytes());
        for &handle in self.live.values() {
            digest.update(handle.slot.to_le_bytes());
            digest.update(handle.generation.to_le_bytes());
            if let Some(Actor::AreaEntry(switch)) = self.slots.get(handle) {
                digest.update(b"authored-area-entry/v1");
                digest.update(switch.position.x.to_le_bytes());
                digest.update(switch.position.y.to_le_bytes());
                digest.update(switch.position.z.to_le_bytes());
                digest.update([switch.phase, u8::from(switch.fired)]);
            }
            if let Some(Actor::SecretPortal(portal)) = self.slots.get(handle) {
                digest.update(b"authored-secret-portal/v1");
                digest.update(serde_json::to_vec(portal).expect("portal state serializes"));
            }
            if let Some(Actor::Effect(kind, row, origin)) = self.slots.get(handle) {
                match origin {
                    EffectOrigin::SummonExpiry => digest.update(b"authored-summon-impact/v1"),
                    EffectOrigin::CreatureShot(firefly_shots::Shooter::Firefly) => {
                        digest.update(b"authored-firefly-impact/v1")
                    }
                    EffectOrigin::CreatureShot(firefly_shots::Shooter::Dragon) => {
                        digest.update(b"authored-dragon-impact/v1")
                    }
                    EffectOrigin::CreatureDeath => (),
                }
                digest.update(b"authored-source-effect/v1");
                digest.update([match kind {
                    crate::level_definition::EffectKind::RadialExplosion => 1,
                    crate::level_definition::EffectKind::Impact => 0,
                    _ => unreachable!("admitted effect"),
                }]);
                digest.update(&row.record);
            }
            if let Some(Actor::SummonExpiryVisual(row)) = self.slots.get(handle) {
                digest.update(b"authored-summon-expiry/v1");
                digest.update(&row.record);
            }
            if let Some(Actor::Stone(stone)) = self.slots.get(handle) {
                digest.update(b"authored-stone/v1");
                digest.update(stone.position.x.to_le_bytes());
                digest.update(stone.position.y.to_le_bytes());
                digest.update(stone.position.z.to_le_bytes());
                if stone.hidden { digest.update(b"hidden"); }
            }
            if let Some(Actor::FireballPickup(pickup)) = self.slots.get(handle) {
                digest.update(b"authored-fireball-pickup/v1");
                digest.update(pickup.position.x.to_le_bytes());
                digest.update(pickup.position.y.to_le_bytes());
                digest.update(pickup.position.z.to_le_bytes());
                digest.update([
                    pickup.phase,
                    u8::from(pickup.holder),
                    u8::from(pickup.hidden),
                ]);
            }
            if let Some(Actor::ManaSphere(_, sphere)) = self.slots.get(handle) {
                digest.update(sphere.position.x.to_le_bytes());
                digest.update(sphere.position.y.to_le_bytes());
                digest.update(sphere.position.z.to_le_bytes());
                digest.update(sphere.velocity_x.to_le_bytes());
                digest.update(sphere.velocity_y.to_le_bytes());
                digest.update(sphere.vertical_velocity.to_le_bytes());
                digest.update(sphere.mana.to_le_bytes());
                digest.update([sphere.phase]);
            }
            if let Some(Actor::ArcherArrow(arrow) | Actor::SkeletonArrow(arrow)) =
                self.slots.get(handle)
            {
                archers::hash_arrow(&mut digest, arrow);
            }
            if let Some(Actor::CreatureShot(shot)) = self.slots.get(handle) {
                shot.hash(&mut digest);
            }
            if let Some(Actor::FireflySplash(splash)) = self.slots.get(handle) {
                splash.hash(&mut digest);
            }
            if let Some(Actor::Fireball(shot)) = self.slots.get(handle) {
                let flight = shot.flight;
                digest.update(flight.position.x.to_le_bytes());
                digest.update(flight.position.y.to_le_bytes());
                digest.update(flight.position.z.to_le_bytes());
                digest.update(flight.life.to_le_bytes());
                digest.update(flight.yaw.to_le_bytes());
                digest.update(flight.pitch.to_le_bytes());
                digest.update(flight.speed.to_le_bytes());
                digest.update(shot.damage.to_le_bytes());
            }
        }
        self.receipt = digest.finalize().into();
    }
}
