//! MC2 simulation orchestration across campaign missions.
//!
//! This child of `native_world` binds source-ordered visits to domain owners.
//! Mission identity selects content; it does not select a second simulation.
use crate::FlightProfile;
#[cfg(test)]
use crate::FlightWorld;
#[cfg(test)]
use crate::native_world::{
    BeeCreatureOrigin, BeeCreatureRuntime, CASTLE_SPELL_FAMILY, ENTITY_DRAW_DISABLED_BIT,
    EntitySpecialRelation, FireballProjectileOrigin, HouseStepEvent, LEVEL2_NYPHUR_ENTITY_INDEX,
    SPELL_TIER_THRESHOLDS, ArenaObjectKind, EconomyEvent, LevelExitSequence,
    MapType, PLAYER_LEGACY_RECORD_BYTES, POSSESSION_SPELL_FAMILY, RenderableMapSeed,
    RuntimeRelation, SOURCE_SPELL_INDEX_MAP, SourceAudioCallTag, VillagerStepEffect, area_damage,
    campaign_shared_families, creatures,
    economy, next_rng16, source_target, summon_army,
};
use crate::native_world::{
    CollisionMaskBank, CollisionMaskLookupError, EntitySnapshot, GoatState, BadStone,
    ArenaCursorRow, WorldObjectState, SettlementState,
    CampaignSpellState, Mc2DispatchEvent, Mc2Simulation, MissionContentSession,
    NativeWorldError, PlayerSnapshot, Result, RuntimeSnapshot, SessionTerrain,
};
#[cfg(test)]
use crate::native_world::{
    LEVEL2_BEE_CONTACT_RADIUS, LEVEL2_BEE_MOVEMENT_SKIP_BIT, LEVEL2_NYPHUR_POSSESSION_HOLDER_INDEX,
    LEVEL2_OBJECTIVE_POINT_RADIUS, SpellEvent, NativeWorld,
    POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT, POSSESSION_PROJECTILE_SPEED, RuntimeStage,
    SOURCE_REPLACEABLE_FLAG, campaign_castle_stage_footprints, day_color_phases,
    spell_tier_profile, wrap_source_angle,
};
#[cfg(test)]
use crate::{FlightEvent, PlayerCommand, Position, heading_for_positions};
pub(crate) use spell_progress::CarriedSpellProgress;
pub(super) use spell_progress::{award_family_spell_experience, publish_family_spell_progression};
use spell_progress::{
    award_source_spell_experience, publish_spell_progression, source_spell_census,
};

#[cfg(test)]
use std::collections::BTreeSet;
#[cfg(test)]
use std::path::PathBuf;

#[cfg(test)]
#[path = "../simulation_tests/trace.rs"]
mod test_trace;
#[cfg(test)]
use test_trace::{
    ARCHER_CHILD_DAMAGE_RECEIPTS, ActorContactTrace, CF10_PRODUCTION_SCHEDULE_RECEIPTS,
    CREATURE17_TRACE, CURRENT_ACTOR_CONTACT_SOURCE, FIREFLY_ATTACK_TRACE, MODEL9_CALLBACK_TRACE,
    MODEL9_CONVERSION_RECEIPTS, TRANSPORT_AUDIO_TRACE,
};
#[cfg(test)]
pub(crate) use test_trace::{
    ActorContactDamageReceipt, ArcherChildDamageReceipt, BossSoundBoundaryReceipt,
    Creature17CallbackReceipt, Creature17FlightReceipt, Creature17ImpactReceipt,
    Creature17SlowingReceipt, Creature17Trace, DolmenTerrainBoundaryReceipt, FireflyAttackTrace,
    FireflyFireballLaunchReceipt, MeteorAcquisitionReceipt, MeteorImpactBirthReceipt,
    MeteorLaunchReceipt, Model9CallbackReceipt, Model9CallbackState, Model9ConversionOutcome,
    Model9ConversionReceipt, MorphFollowerReceipt, MorphPaymentReceipt, SourceSpellImpactReceipt,
    SourceSpellLaunchReceipt, TransportAudioBoundaryReceipt,
};
#[cfg(test)]
#[path = "../simulation_tests/support.rs"]
mod test_support;
#[cfg(test)]
pub(crate) use test_support::{
    WorldObjectTestView, SettlementTestView, CampaignSpellTestView,
};

mod animation;
mod archer;
mod area_effects;
mod bootstrap;
mod boss;
mod castle_children;
mod castle_spell;
mod coop;
mod creature_callbacks;
mod creature_spawn;
mod creature_targets;
mod dynamic_visit;
mod effect_spawn;
mod effects;
mod entity_presentation;
mod field_callbacks;
mod fireball;
mod firefly;
mod flight;
mod goat;
mod group_spawn;
mod group_triggers;
mod historical_replay;
mod hud;
mod mission_menu;
mod model9;
mod morph;
mod multipart;
mod notifications;
mod objectives;
mod opponents;
mod participants;
mod player_lifecycle;
mod possession;
mod projectiles;
mod rival_lifecycle;
mod rival_spells;
mod scenery;
mod semantic_binding;
mod settlement;
mod shared_effects;
mod sight;
mod source_settings;
mod speed;
mod spell_input;
mod spell_parents;
mod spell_progress;
mod spell_projection;
mod state_digest;
mod switches;
mod terrain_controls;
mod turn;
mod visit_validation;
mod world_spawn;
mod wizard_classes;

mod audio;
mod creature_dispatch;
mod dynamic_phase;
mod projectile_launch;
mod projectile_threat;
mod source_pass;
mod source_routing;
#[cfg(test)]
use creature_dispatch::validate_creature as validate_semantic_creature_dispatch;
mod spell_dispatch;
mod world_dispatch;

#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::Arc;

use crate::campaign::source_arena::SourceArena;

use crate::campaign::dispatch::{DispatchSite, ExistingHandler};
#[cfg(test)]
use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt, SourcePass};
#[cfg(test)]
use crate::campaign::source_arena::SourceEntityHandle;
use crate::campaign::spec::{BehaviorKey, BehaviorSelector};
use crate::campaign::state::CampaignState;
#[cfg(test)]
use crate::campaign::state::{ResetReceipt, SemanticLevelBindings};
#[cfg(test)]
use crate::level_definition::{
    BuildingKind, CreatureKind, ItemKind, ObjectiveCondition, SceneryKind, SpellKind, SwitchKind,
};

#[cfg(test)]
use crate::native_world::campaign_shared_families::MC2_SKELETON_ASSETS;

#[cfg(test)]
#[path = "../player_lifecycle_tests.rs"]
pub(crate) mod player_lifecycle_tests;

/// Typed payload selected from the fixed numeric source slot at visit time.
///
/// This replaces the former friendly `u8` route tags.  The payload locates
/// the authoritative carrier; the compiled registry remains the authority
/// that selects which accepted handler family may receive it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SourceRoute {
    SpeedPickup,
    BadStone,
    House,
    Villager,
    Dolmen,
    ExitSwitch,
    CastleRoot,
    Dynamic(ArenaCursorRow),
    Goat,
    /// A package-imported class-15 row. The row starts as an ordinary pickup
    /// and becomes the active spell holder in place after acquisition.
    ImportedSpellSource,
    Player,
    Nyphur,
    PossessionHolder,
    CastleHolder,
    FireballHolder,
    /// A descriptor-backed lossless source row whose behavior is selected by
    /// its exact registry key rather than a level-specific typed slot.
    Imported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResolvedSourceVisit {
    key: BehaviorKey,
    handler: ExistingHandler,
    route: SourceRoute,
    phase: Option<u8>,
    /// Source-time resources for the existing scheduler receipts. This lets
    /// temporal integration checks distinguish a charge from a later transfer.
    #[cfg(test)]
    player_resources: Option<(
        crate::campaign::source_arena::SourceEntityHandle,
        i32,
        i32,
        i32,
    )>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(private_interfaces)]
pub(crate) enum ResolvedSourcePlan {
    Callback(ResolvedSourceVisit),
    /// A live selector whose UpdateEntities table word matches but whose
    /// callback address is null. The numeric cursor retains it unchanged.
    NoCallback {
        key: BehaviorKey,
        route: SourceRoute,
        phase: Option<u8>,
    },
    /// A live row whose class/action selector does not match any entry in its
    /// source action table. `UpdateEntities_57730` disables drawing without
    /// invoking a callback or advancing byte 0x3E, then the following pass
    /// prologue reclaims the row.
    InvalidSelectorHide {
        key: BehaviorKey,
        route: SourceRoute,
        phase: Option<u8>,
    },
    /// A live row whose selector is not admitted by the compiled registry, or
    /// whose retained carrier cannot lawfully feed the selected handler.
    Unknown {
        key: BehaviorKey,
        route: SourceRoute,
        phase: Option<u8>,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EpiloguePolicy {
    /// The source callback body is deliberately phase-free; the scheduler
    /// advances the current occupant after callback return.
    SchedulerAdvance {
        before: u8,
        route: SourceRoute,
        generation: u32,
    },
    /// Retained delegates still contain their historical common increment.
    /// The scheduler verifies exactly one advance and supplies it only when a
    /// bounded callback exit returned before that common tail. Dynamic slot
    /// generation distinguishes a retained row from NewEvent replacement.
    EnsureDelegateAdvanced {
        before: u8,
        route: SourceRoute,
        generation: Option<u32>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CleanupPolicy {
    HideInvalidSelector,
}

impl Mc2Simulation {
    fn source_visit_lookup(&self) -> source_routing::SourceVisitLookup<'_> {
        let live = &self.session.state.live;
        source_routing::SourceVisitLookup {
            arena: &live.arena,
            spells: &live.shared_spells,
            ordinary: &live.ordinary,
            goats: &live.goats,
            bad_stones: &live.bad_stones,
            replay_legacy_spell_pickup: self.session.replay_policy.legacy_spell_pickup,
            #[cfg(test)]
            local_player: live.core.state.entity_index,
        }
    }

    fn hide_invalid_selector(
        &mut self,
        source_slot: u16,
    ) -> std::result::Result<(), String> {
        self.session
            .state
            .live
            .arena
            .hide_dynamic_invalid_selector(source_slot)
            .then_some(())
            .ok_or_else(|| {
                format!(
                    "invalid-selector cleanup lost the current typed occupant at source slot {source_slot}"
                )
            })
    }
}

fn update_key(class: u8, action: u8) -> BehaviorKey {
    BehaviorKey {
        dispatch_site: DispatchSite::UpdateEntities.id(),
        selector: BehaviorSelector::ClassAction { class, action },
    }
}

impl ResolvedSourcePlan {
    fn route(&self) -> SourceRoute {
        match self {
            Self::Callback(visit) => visit.route,
            Self::NoCallback { route, .. }
            | Self::InvalidSelectorHide { route, .. }
            | Self::Unknown { route, .. } => *route,
        }
    }

    fn phase(&self) -> Option<u8> {
        match self {
            Self::Callback(visit) => visit.phase,
            Self::NoCallback { phase, .. }
            | Self::InvalidSelectorHide { phase, .. }
            | Self::Unknown { phase, .. } => *phase,
        }
    }

    #[cfg(test)]
    pub(crate) fn registry_key(&self) -> &BehaviorKey {
        match self {
            Self::Callback(visit) => &visit.key,
            Self::NoCallback { key, .. }
            | Self::InvalidSelectorHide { key, .. }
            | Self::Unknown { key, .. } => key,
        }
    }

    #[cfg(test)]
    pub(crate) fn observed_phase(&self) -> Option<u8> {
        self.phase()
    }

    #[cfg(test)]
    pub(crate) fn observed_dynamic_cursor_row(&self) -> Option<ArenaCursorRow> {
        match self.route() {
            SourceRoute::Dynamic(row) => Some(row),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn observed_dynamic_handle(&self) -> Option<SourceEntityHandle> {
        match self.route() {
            SourceRoute::Dynamic(row) => Some(SourceEntityHandle {
                source_slot: row.source_slot,
                generation: row.generation,
            }),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn observed_player_resources(
        &self,
    ) -> Option<(
        crate::campaign::source_arena::SourceEntityHandle,
        i32,
        i32,
        i32,
    )> {
        match self {
            Self::Callback(visit) => visit.player_resources,
            _ => None,
        }
    }
}

impl Mc2Simulation {
    /// Observational source phase for the private MC2 compatibility transport.
    /// This exposes the existing scheduler carrier, not a neutral gameplay API.
    pub fn cf10_live_source_phase(&self, source_slot: u16) -> Option<u8> {
        self.resolve_source_plan(
            source_slot,
            self.session.state.live.core.state.entity_index,
        )
        .and_then(|plan| plan.phase())
    }

    #[must_use]
    pub(crate) fn source_global_rng(&self) -> u32 {
        self.session.state.live.arena.global_rng
    }

    pub(crate) fn campaign_state(&self) -> &CampaignState {
        &self.session.state
    }

    /// Mutably borrow the canonical campaign carrier.
    pub(crate) fn campaign_state_mut(&mut self) -> &mut CampaignState {
        &mut self.session.state
    }

    #[must_use]
    pub(crate) fn source_arena(&self) -> &SourceArena {
        &self.session.state.live.arena
    }

    pub(crate) fn source_arena_mut(&mut self) -> &mut SourceArena {
        &mut self.session.state.live.arena
    }

    /// Borrow the one terrain owner used by all Level 2 production handlers.
    pub fn canonical_terrain(&self) -> &SessionTerrain {
        self.campaign_state().terrain()
    }

    /// Mutably borrow the one terrain owner used by terrain-changing handlers.
    pub(crate) fn canonical_terrain_mut(&mut self) -> &mut SessionTerrain {
        self.campaign_state_mut().terrain_mut()
    }

    #[must_use]
    pub fn profile(&self) -> FlightProfile {
        self.session.definition.profile
    }

    /// Immutable owner-package identity carried from the validated Level 2
    /// inspection into this live reset session.
    #[must_use]
    pub fn package_sha256(&self) -> &str {
        &self.session.definition.package_sha256
    }

    /// Borrow the immutable source-exact Level 2 collision bank retained by
    /// this reset session. A historical v3 session has no collision authority.
    #[must_use]
    pub fn collision_mask_bank(&self) -> Option<&CollisionMaskBank> {
        self.session.definition.collision_masks.as_ref()
    }

    /// Query remc2 model-45 occupancy through the authoritative session bank.
    pub fn model45_occupancy(&self, selector: u16, x: i32, y: i32) -> Result<bool> {
        let bank = self.collision_mask_bank().ok_or_else(|| {
            NativeWorldError::new("Level 2 collision occupancy requires a qualified v4 package")
        })?;
        bank.model45_occupancy(selector, x, y)
            .map_err(|error: CollisionMaskLookupError| {
                NativeWorldError::new(format!("model-45 occupancy lookup failed: {error:?}"))
            })
    }

    #[must_use]
    pub fn entities(&self) -> &[EntitySnapshot] {
        self.session.state.live.arena.entities()
    }

    /// Revision for session commands, snapshots and draw receipts. During a
    /// multiplayer exit the shared turn advances while a wizard's flight
    /// clock can stop. Solo play keeps the original flight clock.
    #[must_use]
    pub fn campaign_tick(&self) -> u64 {
        self.lockstep_tick.unwrap_or(self.state.tick)
    }

    #[must_use]
    pub fn semantic_level_definition(&self) -> Option<&crate::level_definition::LevelDefinition> {
        self.session.definition.semantic_level()
    }

    #[must_use]
    pub fn players(&self) -> &[PlayerSnapshot] {
        &self.session.state.live.core.players
    }

    #[must_use]
    pub fn runtime(&self) -> &RuntimeSnapshot {
        &self.session.state.live.core.runtime
    }

    #[must_use]
    pub fn bad_stones(&self) -> &[BadStone] {
        &self.session.state.live.bad_stones
    }

    #[must_use]
    pub fn shared_spells(&self) -> &CampaignSpellState {
        &self.session.state.live.shared_spells
    }

    #[must_use]
    pub fn shared_spells_mut(&mut self) -> &mut CampaignSpellState {
        &mut self.session.state.live.shared_spells
    }

    #[must_use]
    pub fn world_objects(&self) -> &WorldObjectState {
        &self.session.state.live.arena.objects
    }

    /// A presentation substitution must stop when this effect address is
    /// reclaimed or reused, even if its old impact remains in the journal.
    pub fn is_current_voxel_impact_child(&self, slot: u16, generation: u32) -> bool {
        let arena = &self.session.state.live.arena;
        arena.objects.slot_generation(slot) == generation
            && arena
                .entities
                .get(usize::from(slot))
                .is_some_and(|row| row.active && (row.class, row.model) == (10, 0))
    }

    #[must_use]
    pub fn world_objects_mut(&mut self) -> &mut WorldObjectState {
        &mut self.session.state.live.arena.objects
    }

    #[must_use]
    pub fn ordinary(&self) -> &SettlementState {
        &self.session.state.live.ordinary
    }

    #[must_use]
    pub fn ordinary_mut(&mut self) -> &mut SettlementState {
        &mut self.session.state.live.ordinary
    }
}

impl Mc2Simulation {
    #[must_use]
    pub fn goats(&self) -> &[GoatState] {
        self.session.state.live.goats.goats()
    }

    #[must_use]
    pub fn mission(&self) -> &MissionContentSession {
        &self.session.state.live.mission
    }

    #[must_use]
    pub fn dispatch_events(&self) -> &[Mc2DispatchEvent] {
        &self.session.state.scratch.dispatch_events
    }

    // Reuse only within this immutable observation. Entity indices and dynamic
    // lighting also belong to the terrain digest, so a terrain revision alone
    // would not be a valid key for a cache spanning simulation updates.

    // Pre-source-HUD replay history retains this exact player-only clock and
    // its original position before objective service. New frames use above.

    // PaletteChanges runs in the outer-frame prefix, including while entity
    // dispatch is paused. PresentObjective requests the following frame's flash.
}

#[cfg(test)]
#[path = "../simulation_tests/mod.rs"]
mod tests;
