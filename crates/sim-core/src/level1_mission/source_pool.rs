//! Source slot allocation, replacement, and raw records in the opening mission.

use super::actors::Level1ActorKind;
use super::ambient::Level1AmbientEntity;
use super::targeting::{TargetingSourceLists, class_5_model_list_member};
use super::{ENTITY_POOL_SIZE, Level1MissionState, MISSION_ACTOR_CLASS};
use crate::Position;
use crate::campaign::mc2_rules::archer::{
    ARCHER_ARROW_PROJECTILE_CLASS, ARCHER_ARROW_PROJECTILE_MODEL,
};
use crate::campaign::mc2_rules::effects::{
    DEATH_BURST_ACTION, DEATH_BURST_CLASS, DEATH_BURST_MODEL, DeathBurst, GROUND_FIRE_ACTION,
    GROUND_FIRE_MODEL, WATER_SPLASH_MODEL,
};
use crate::campaign::mc2_rules::multipart::{
    MULTIPART_KILL_ACTION, MULTIPART_MODEL, MULTIPART_SEGMENT_ACTION,
};
use crate::campaign::mc2_rules::pickups::{SPELL_PICKUP_CLASS, SPELL_RESPAWNING_PICKUP_ACTIONS};
use crate::campaign::mc2_rules::player::{
    PLAYER_DEATH_MARKER_ACTION, PLAYER_DEATH_MARKER_CLASS, PLAYER_DEATH_MARKER_MODEL,
};
use crate::campaign::mc2_rules::scenery::{
    CHECKPOINT_SMOKE_ACTION, CHECKPOINT_SMOKE_CLASS, CHECKPOINT_SMOKE_MODEL,
};
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, SourceSlot, clear_source_record};
use crate::renderable_map_chain::{RenderableMapChains, RenderableMapSeed};
use crate::source_sprite_tmap::{
    Level1SourceSpawnKind, resident_spawn_kind, spell_pickup_spawn_kind,
};
use crate::spells::castle::source::{
    CASTLE_ASSOCIATION_ACTION, CASTLE_ASSOCIATION_CLASS, CASTLE_ASSOCIATION_LIFE,
    CASTLE_ASSOCIATION_MODEL, CASTLE_CONSTRUCTION_ACTION, CASTLE_CONSTRUCTION_CLASS,
    CASTLE_CONSTRUCTION_MODEL, CASTLE_DEFENSE_ACTION, CASTLE_DEFENSE_CLASS, CASTLE_DEFENSE_MODEL,
    CASTLE_PROJECTILE_ACTION, CASTLE_PROJECTILE_CLASS, CASTLE_PROJECTILE_MODEL, CASTLE_ROOT_ACTION,
    CASTLE_ROOT_CLASS, CASTLE_ROOT_MODEL, CastleAssociationEffect,
};
use crate::spells::fireball::{
    FIREBALL_IMPACT_CLASS, FIREBALL_IMPACT_MODEL, FIREBALL_PROJECTILE_CLASS,
    FIREBALL_PROJECTILE_MODEL,
};
use crate::spells::possession::{
    POSSESSION_ATTRACTION_ACTION, POSSESSION_ATTRACTION_MODEL, POSSESSION_IMPACT_ACTION,
    POSSESSION_IMPACT_CLASS, POSSESSION_IMPACT_MODEL, POSSESSION_PROJECTILE_ACTION,
    POSSESSION_PROJECTILE_CLASS, POSSESSION_PROJECTILE_MODEL, POSSESSION_STRONG_IMPACT_ACTION,
    POSSESSION_STRONG_IMPACT_MODEL, POSSESSION_STRONG_PROJECTILE_ACTION,
    POSSESSION_STRONG_PROJECTILE_MODEL,
};
use crate::spells::speed::{SPEED_TRAIL_ACTION, SPEED_TRAIL_CLASS, SPEED_TRAIL_MODEL};
use crate::world::mana::{
    MANA_CARRIER_ACTION, MANA_CARRIER_CLASS, MANA_CARRIER_MODEL, MANA_SPHERE_ACTION,
    MANA_SPHERE_CLASS, MANA_SPHERE_MODEL,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum AuthoredAllocationState {
    Dormant,
    Active,
    PendingDelete,
    Released,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SourceOccupant {
    Reserved,
    ImportedLive,
    Authored(u16),
    PlayerFireball(u32),
    ArcherArrow(u32),
    FireflyFireball(u32),
    CastleBuild(u32),
    CastleRoot(u32),
    CastleConstruction(u32),
    CastleDefense(u32),
    CastleDefenseShot(u32),
    CastleAssociation(u32),
    Possession(u32),
    PossessionImpact(u32),
    GroundFire(u32),
    PossessionAttraction(u32),
    StrongPossessionImpact(u32),
    FireballImpact(u32),
    WaterSplash(u32),
    ManaSphere(u32),
    ManaCarrier(u32),
    DeathBurst(u32),
    PlayerDeathMarker(u16),
    SpeedTrail(u32),
    CheckpointSmoke(u32),
    SpellPickup {
        family: u8,
    },
    Ambient(u16),
    MultipartSegment(u16),
    Resident {
        source_entity_index: u16,
        model: u8,
        action: u8,
    },
}

impl SourceOccupant {
    pub(super) fn source_spawn_kind(self) -> Result<Level1SourceSpawnKind, String> {
        match self {
            Self::Reserved => Ok(Level1SourceSpawnKind::Reserved),
            Self::ImportedLive => Ok(Level1SourceSpawnKind::ImportedResetTuple),
            // The open authored payload is validated against the canonical
            // 308-record activation manifest by the source-sprite census.
            Self::Authored(_) => Ok(Level1SourceSpawnKind::AuthoredActivationTuple),
            Self::PlayerFireball(_) => Ok(Level1SourceSpawnKind::PlayerFireball),
            Self::ArcherArrow(_) => Ok(Level1SourceSpawnKind::ArcherArrow),
            Self::FireflyFireball(_) => Ok(Level1SourceSpawnKind::FireflyFireball),
            Self::CastleBuild(_) => Ok(Level1SourceSpawnKind::CastleBuild),
            Self::CastleRoot(_) => Ok(Level1SourceSpawnKind::CastleRoot),
            Self::CastleConstruction(_) => Ok(Level1SourceSpawnKind::CastleConstruction),
            Self::CastleDefense(_) => Ok(Level1SourceSpawnKind::CastleDefenseController),
            Self::CastleDefenseShot(_) => Ok(Level1SourceSpawnKind::CastleDefenseShot),
            Self::CastleAssociation(_) => Ok(Level1SourceSpawnKind::CastleAssociation),
            Self::Possession(_) => Ok(Level1SourceSpawnKind::Possession),
            Self::PossessionImpact(_) => Ok(Level1SourceSpawnKind::PossessionImpact),
            Self::GroundFire(_) => Ok(Level1SourceSpawnKind::GroundFire),
            Self::PossessionAttraction(_) => Ok(Level1SourceSpawnKind::PossessionAttraction),
            Self::StrongPossessionImpact(_) => Ok(Level1SourceSpawnKind::StrongPossessionImpact),
            Self::FireballImpact(_) => Ok(Level1SourceSpawnKind::FireballImpact),
            Self::WaterSplash(_) => Ok(Level1SourceSpawnKind::WaterSplash),
            Self::ManaSphere(_) => Ok(Level1SourceSpawnKind::ManaSphere),
            Self::ManaCarrier(_) => Ok(Level1SourceSpawnKind::ManaCarrier),
            Self::DeathBurst(_) => Ok(Level1SourceSpawnKind::DeathBurst),
            Self::PlayerDeathMarker(_) => Ok(Level1SourceSpawnKind::PlayerDeathMarker),
            Self::SpeedTrail(_) => Ok(Level1SourceSpawnKind::SpeedTrail),
            Self::CheckpointSmoke(_) => Ok(Level1SourceSpawnKind::CheckpointSmoke),
            Self::SpellPickup { family } => spell_pickup_spawn_kind(family),
            Self::Ambient(_) => Ok(Level1SourceSpawnKind::Ambient),
            Self::MultipartSegment(_) => Ok(Level1SourceSpawnKind::MultipartSegment),
            Self::Resident { model, action, .. } => resident_spawn_kind(model, action),
        }
    }

    const fn dynamic_shape(self) -> Option<(u8, u8, u8)> {
        match self {
            Self::PlayerFireball(_) | Self::FireflyFireball(_) => {
                Some((FIREBALL_PROJECTILE_CLASS, FIREBALL_PROJECTILE_MODEL, 0))
            }
            Self::ArcherArrow(_) => Some((
                ARCHER_ARROW_PROJECTILE_CLASS,
                ARCHER_ARROW_PROJECTILE_MODEL,
                13,
            )),
            Self::CastleBuild(_) => Some((
                CASTLE_PROJECTILE_CLASS,
                CASTLE_PROJECTILE_MODEL,
                CASTLE_PROJECTILE_ACTION,
            )),
            Self::CastleRoot(_) => Some((CASTLE_ROOT_CLASS, CASTLE_ROOT_MODEL, CASTLE_ROOT_ACTION)),
            Self::CastleConstruction(_) => Some((
                CASTLE_CONSTRUCTION_CLASS,
                CASTLE_CONSTRUCTION_MODEL,
                CASTLE_CONSTRUCTION_ACTION,
            )),
            Self::CastleDefense(_) => Some((
                CASTLE_DEFENSE_CLASS,
                CASTLE_DEFENSE_MODEL,
                CASTLE_DEFENSE_ACTION,
            )),
            // `sub_6DCA0` selects one of five concrete constructors. The
            // caller binds that exact post-rewrite tuple after allocation.
            Self::CastleDefenseShot(_) => None,
            Self::CastleAssociation(_) => Some((
                CASTLE_ASSOCIATION_CLASS,
                CASTLE_ASSOCIATION_MODEL,
                CASTLE_ASSOCIATION_ACTION,
            )),
            Self::Possession(_) => Some((
                POSSESSION_PROJECTILE_CLASS,
                POSSESSION_PROJECTILE_MODEL,
                POSSESSION_PROJECTILE_ACTION,
            )),
            Self::PossessionImpact(_) => Some((
                POSSESSION_IMPACT_CLASS,
                POSSESSION_IMPACT_MODEL,
                POSSESSION_IMPACT_ACTION,
            )),
            Self::GroundFire(_) => {
                Some((FIREBALL_IMPACT_CLASS, GROUND_FIRE_MODEL, GROUND_FIRE_ACTION))
            }
            Self::PossessionAttraction(_) => Some((
                FIREBALL_IMPACT_CLASS,
                POSSESSION_ATTRACTION_MODEL,
                POSSESSION_ATTRACTION_ACTION,
            )),
            Self::StrongPossessionImpact(_) => Some((
                POSSESSION_IMPACT_CLASS,
                POSSESSION_STRONG_IMPACT_MODEL,
                POSSESSION_STRONG_IMPACT_ACTION,
            )),
            Self::FireballImpact(_) => Some((FIREBALL_IMPACT_CLASS, FIREBALL_IMPACT_MODEL, 0)),
            Self::WaterSplash(_) => Some((FIREBALL_IMPACT_CLASS, WATER_SPLASH_MODEL, 5)),
            Self::ManaSphere(_) => Some((MANA_SPHERE_CLASS, MANA_SPHERE_MODEL, MANA_SPHERE_ACTION)),
            Self::ManaCarrier(_) => {
                Some((MANA_CARRIER_CLASS, MANA_CARRIER_MODEL, MANA_CARRIER_ACTION))
            }
            Self::DeathBurst(_) => Some((DEATH_BURST_CLASS, DEATH_BURST_MODEL, DEATH_BURST_ACTION)),
            Self::PlayerDeathMarker(_) => Some((
                PLAYER_DEATH_MARKER_CLASS,
                PLAYER_DEATH_MARKER_MODEL,
                PLAYER_DEATH_MARKER_ACTION,
            )),
            Self::SpeedTrail(_) => Some((SPEED_TRAIL_CLASS, SPEED_TRAIL_MODEL, SPEED_TRAIL_ACTION)),
            Self::CheckpointSmoke(_) => Some((
                CHECKPOINT_SMOKE_CLASS,
                CHECKPOINT_SMOKE_MODEL,
                CHECKPOINT_SMOKE_ACTION,
            )),
            Self::SpellPickup { family } => Some((
                SPELL_PICKUP_CLASS,
                family,
                SPELL_RESPAWNING_PICKUP_ACTIONS[family as usize],
            )),
            Self::Ambient(_) => None,
            Self::MultipartSegment(_) => Some((
                MISSION_ACTOR_CLASS,
                MULTIPART_MODEL,
                MULTIPART_SEGMENT_ACTION,
            )),
            Self::Resident { model, action, .. } => Some((MISSION_ACTOR_CLASS, model, action)),
            Self::Reserved | Self::ImportedLive | Self::Authored(_) => None,
        }
    }

    pub(super) fn dynamic_shape_matches(self, record: SourceSlot) -> bool {
        if matches!(self, Self::Possession(_)) {
            return record.class == POSSESSION_PROJECTILE_CLASS
                && matches!(
                    (record.model, record.action),
                    (POSSESSION_PROJECTILE_MODEL, POSSESSION_PROJECTILE_ACTION)
                        | (
                            POSSESSION_STRONG_PROJECTILE_MODEL,
                            POSSESSION_STRONG_PROJECTILE_ACTION
                        )
                );
        }
        let Some((class, model, action)) = self.dynamic_shape() else {
            return true;
        };
        if matches!(self, Self::MultipartSegment(_)) {
            // A multipart segment keeps its typed source-pool occupant while
            // its source row briefly uses action 29 during kill/removal. The
            // row remains map-linked until the source cleanup phase, so this
            // is a known lifecycle transition rather than an unknown tuple.
            return (record.class, record.model) == (class, model)
                && matches!(
                    record.action,
                    MULTIPART_SEGMENT_ACTION | MULTIPART_KILL_ACTION
                );
        }
        (record.class, record.model, record.action) == (class, model, action)
    }
}

pub(super) fn bind_dynamic_source_record(
    slots: &mut [SourceSlot],
    source_slot: u16,
    occupant: SourceOccupant,
    global_rng: u32,
) {
    occupant
        .source_spawn_kind()
        .unwrap_or_else(|error| panic!("source slot {source_slot}: {error}"));
    let Some((class, model, action)) = occupant.dynamic_shape() else {
        return;
    };
    let record = &mut slots[usize::from(source_slot)];
    record.active = true;
    record.class = class;
    record.model = model;
    record.action = action;
    record.phase = 0;
    record.entity_rng = source_slot.wrapping_add(global_rng as u16);
    record.control_flags = 8;
}

pub(super) fn bind_castle_association(
    association_slot: u16,
    source_slots: &mut [SourceSlot],
    castle_associations: &mut Vec<CastleAssociationEffect>,
    next_effect_id: &mut u32,
    global_rng: u32,
    owner_entity_index: u16,
    position: Position,
) -> u16 {
    let association_id = *next_effect_id;
    let occupant = SourceOccupant::CastleAssociation(association_id);
    bind_dynamic_source_record(source_slots, association_slot, occupant, global_rng);
    *next_effect_id = next_effect_id.wrapping_add(1).max(1);
    castle_associations.push(CastleAssociationEffect {
        id: association_id,
        source_entity_index: association_slot,
        owner_entity_index,
        position,
        life: CASTLE_ASSOCIATION_LIFE,
        update_count: 0,
        collision_attempted: false,
        active: true,
    });
    association_slot
}

/// The bounded remc2 entity arena for the Level 1 slice.
///
/// Gameplay objects remain in typed vectors while the port is being recovered,
/// but every live object must own exactly one source slot in this arena.  Slot
/// zero is the original sentinel.  The free stack is stored in the same order
/// as remc2: `pop()` returns the lowest available slot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Level1SourcePool {
    pub(super) occupants: Box<[Option<SourceOccupant>]>,
    pub(super) disabled: Box<[bool]>,
    pub(super) replaceable: Box<[bool]>,
    pub(super) free_stack: Vec<u16>,
    pub(super) replaceable_stack: Vec<u16>,
    pub(super) raw_replaceable_cursor: i32,
    pub(super) replaced_imported_slots: Vec<u16>,
    pub(super) replaced_authored_slots: Vec<(u16, u16)>,
    pub(super) fallback_allocation_count: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SourcePoolAllocationRollback {
    pub(super) slot: u16,
    previous_occupant: Option<SourceOccupant>,
    previous_disabled: bool,
    previous_replaceable: bool,
    from_free_stack: bool,
    raw_replaceable_cursor: i32,
    replaced_imported_len: usize,
    replaced_authored_len: usize,
    fallback_allocation_count: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SourceAllocationKind {
    Ordinary,
    Replacement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SourceAllocation {
    pub(super) slot: u16,
    pub(super) kind: SourceAllocationKind,
}

impl Level1SourcePool {
    #[cfg(test)]
    pub(super) fn from_free_stack(free_stack: &[u16]) -> Result<Self, String> {
        let mut occupants = vec![Some(SourceOccupant::ImportedLive); ENTITY_POOL_SIZE];
        occupants[0] = Some(SourceOccupant::Reserved);
        for &slot in free_stack {
            let index = usize::from(slot);
            if slot == 0 || index >= ENTITY_POOL_SIZE {
                return Err("Level 1 free entity-slot stack contains an invalid slot".to_owned());
            }
            if occupants[index].is_none() {
                return Err(format!(
                    "Level 1 free entity-slot stack contains duplicate slot {slot}"
                ));
            }
            occupants[index] = None;
        }
        Ok(Self {
            occupants: occupants.into_boxed_slice(),
            disabled: vec![false; ENTITY_POOL_SIZE].into_boxed_slice(),
            replaceable: vec![false; ENTITY_POOL_SIZE].into_boxed_slice(),
            free_stack: free_stack.to_vec(),
            replaceable_stack: Vec::new(),
            raw_replaceable_cursor: -1,
            replaced_imported_slots: Vec::new(),
            replaced_authored_slots: Vec::new(),
            fallback_allocation_count: 0,
        })
    }

    pub(super) fn from_reset_slots(slots: &[SourceSlot]) -> Result<Self, String> {
        if slots.len() != ENTITY_POOL_SIZE {
            return Err(format!(
                "Level 1 reset source projection must contain exactly {ENTITY_POOL_SIZE} slots"
            ));
        }
        let mut occupants = Vec::with_capacity(ENTITY_POOL_SIZE);
        for (index, slot) in slots.iter().copied().enumerate() {
            if usize::from(slot.index) != index {
                return Err(format!(
                    "Level 1 reset source slot/index mismatch at {index}: {}",
                    slot.index
                ));
            }
            if index == 0 {
                occupants.push(Some(SourceOccupant::Reserved));
            } else if slot.active {
                occupants.push(Some(SourceOccupant::ImportedLive));
            } else {
                occupants.push(None);
            }
        }
        let free_stack = (1..slots.len())
            .rev()
            .filter(|index| !slots[*index].active)
            .map(|index| u16::try_from(index).expect("source pool index fits u16"))
            .collect();
        let replaceable_stack: Vec<u16> = (1..slots.len())
            .rev()
            .filter(|index| slots[*index].active && slots[*index].replaceable())
            .map(|index| u16::try_from(index).expect("source pool index fits u16"))
            .collect();
        let raw_replaceable_cursor =
            i32::try_from(replaceable_stack.len()).expect("replaceable stack length fits i32") - 1;
        Ok(Self {
            occupants: occupants.into_boxed_slice(),
            disabled: vec![false; ENTITY_POOL_SIZE].into_boxed_slice(),
            replaceable: slots
                .iter()
                .map(|slot| slot.replaceable())
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            free_stack,
            replaceable_stack,
            raw_replaceable_cursor,
            replaced_imported_slots: Vec::new(),
            replaced_authored_slots: Vec::new(),
            fallback_allocation_count: 0,
        })
    }

    fn allocate_with_kind(&mut self, occupant: SourceOccupant) -> Option<SourceAllocation> {
        let (slot, from_free_stack) = if let Some(slot) = self.free_stack.pop() {
            (slot, true)
        } else {
            if self.raw_replaceable_cursor < 0 {
                return None;
            }
            let slot = self.replaceable_stack.pop()?;
            self.raw_replaceable_cursor = self.raw_replaceable_cursor.wrapping_sub(1);
            (slot, false)
        };
        if !from_free_stack {
            self.fallback_allocation_count = self.fallback_allocation_count.wrapping_add(1);
        }
        let index = usize::from(slot);
        let was_replaceable = self.replaceable[index];
        let entry = self
            .occupants
            .get_mut(index)
            .expect("validated source slot");
        assert!(
            entry.is_none()
                || was_replaceable
                || matches!(
                    *entry,
                    Some(
                        SourceOccupant::ImportedLive
                            | SourceOccupant::Ambient(_)
                            | SourceOccupant::Authored(_)
                    )
                ),
            "allocatable source slot {slot} has a live typed occupant"
        );
        if *entry == Some(SourceOccupant::ImportedLive) {
            self.replaced_imported_slots.push(slot);
        } else if let Some(SourceOccupant::Authored(authored_index)) = *entry {
            self.replaced_authored_slots.push((slot, authored_index));
        }
        *entry = Some(occupant);
        self.disabled[index] = false;
        self.replaceable[index] = false;
        debug_assert!(
            from_free_stack
                || self.raw_replaceable_cursor
                    == i32::try_from(self.replaceable_stack.len())
                        .expect("replaceable stack length fits i32")
                        - 1
        );
        Some(SourceAllocation {
            slot,
            kind: if from_free_stack {
                SourceAllocationKind::Ordinary
            } else {
                SourceAllocationKind::Replacement
            },
        })
    }

    #[cfg(test)]
    pub(super) fn allocate(&mut self, occupant: SourceOccupant) -> Option<u16> {
        self.allocate_with_kind(occupant)
            .map(|allocation| allocation.slot)
    }

    pub(super) fn next_allocation_rollback(&self) -> Option<SourcePoolAllocationRollback> {
        let (slot, from_free_stack) = self
            .free_stack
            .last()
            .copied()
            .map(|slot| (slot, true))
            .or_else(|| {
                self.replaceable_stack
                    .last()
                    .copied()
                    .map(|slot| (slot, false))
            })?;
        let index = usize::from(slot);
        Some(SourcePoolAllocationRollback {
            slot,
            previous_occupant: self.occupants[index],
            previous_disabled: self.disabled[index],
            previous_replaceable: self.replaceable[index],
            from_free_stack,
            raw_replaceable_cursor: self.raw_replaceable_cursor,
            replaced_imported_len: self.replaced_imported_slots.len(),
            replaced_authored_len: self.replaced_authored_slots.len(),
            fallback_allocation_count: self.fallback_allocation_count,
        })
    }

    pub(super) fn rollback_allocation(&mut self, rollback: SourcePoolAllocationRollback) {
        let index = usize::from(rollback.slot);
        self.occupants[index] = rollback.previous_occupant;
        self.disabled[index] = rollback.previous_disabled;
        self.replaceable[index] = rollback.previous_replaceable;
        self.replaced_imported_slots
            .truncate(rollback.replaced_imported_len);
        self.replaced_authored_slots
            .truncate(rollback.replaced_authored_len);
        self.fallback_allocation_count = rollback.fallback_allocation_count;
        self.raw_replaceable_cursor = rollback.raw_replaceable_cursor;
        if rollback.from_free_stack {
            self.free_stack.push(rollback.slot);
        } else {
            self.replaceable_stack.push(rollback.slot);
        }
    }

    pub(super) fn has_ordinary_free_slot(&self) -> bool {
        !self.free_stack.is_empty()
    }

    #[cfg(test)]
    pub(super) fn release_occupant(&mut self, occupant: SourceOccupant) -> bool {
        let Some(slot) = self
            .occupants
            .iter()
            .position(|candidate| *candidate == Some(occupant))
            .and_then(|index| u16::try_from(index).ok())
        else {
            return false;
        };
        self.reclaim_slot_immediately(slot)
    }

    pub(super) fn disable_slot(&mut self, slot: u16) -> bool {
        if slot == 0 {
            return false;
        }
        let index = usize::from(slot);
        if self.occupants.get(index).is_none_or(Option::is_none) {
            return false;
        }
        self.disabled[index] = true;
        true
    }

    pub(super) fn disable_occupant(&mut self, occupant: SourceOccupant) -> bool {
        let Some(slot) = self
            .occupants
            .iter()
            .position(|candidate| *candidate == Some(occupant))
            .and_then(|index| u16::try_from(index).ok())
        else {
            return false;
        };
        self.disable_slot(slot)
    }

    pub(super) fn replace_occupant(&mut self, slot: u16, occupant: SourceOccupant) {
        let entry = self
            .occupants
            .get_mut(usize::from(slot))
            .expect("validated source slot");
        assert!(entry.is_some(), "cannot replace an unallocated source slot");
        *entry = Some(occupant);
    }

    pub(super) fn mark_replaceable(&mut self, slot: u16) {
        let index = usize::from(slot);
        assert!(
            self.occupants.get(index).is_some_and(Option::is_some),
            "cannot mark an unallocated source slot replaceable"
        );
        self.replaceable[index] = true;
    }

    /// `sub_57F20` is called directly for an absorbed mana sphere, so that
    /// source slot becomes allocatable immediately rather than at the next
    /// `UpdateEntities_57730` sweep.
    pub(super) fn reclaim_slot_immediately(&mut self, slot: u16) -> bool {
        if slot == 0 {
            return false;
        }
        let Some(entry) = self.occupants.get_mut(usize::from(slot)) else {
            return false;
        };
        if entry.is_none() {
            return false;
        }
        *entry = None;
        self.disabled[usize::from(slot)] = false;
        // sub_57F20 moves the current fallback tail into the reclaimed
        // address's position. The resulting order determines the next birth.
        if std::mem::take(&mut self.replaceable[usize::from(slot)])
            && let Some(index) = self.replaceable_stack.iter().position(|&row| row == slot)
        {
            self.replaceable_stack.swap_remove(index);
            self.raw_replaceable_cursor -= 1;
        }
        self.free_stack.push(slot);
        true
    }

    /// `UpdateEntities_57730` reclaims disabled slots in ascending order and
    /// appends them to the existing allocation stack.
    pub(super) fn reclaim_disabled_ascending(&mut self) -> Vec<u16> {
        let mut reclaimed = Vec::new();
        for index in 1..self.occupants.len() {
            if !self.disabled[index] {
                continue;
            }
            let slot = u16::try_from(index).expect("source pool index fits u16");
            self.reclaim_slot_immediately(slot);
            reclaimed.push(slot);
        }
        reclaimed
    }

    /// `sub_49F90` rebuilds the allocation stack by scanning 999 down to 1
    /// immediately before authored group activation.
    pub(super) fn rebuild_free_stack(&mut self) {
        let _ = self.reclaim_disabled_ascending();
        self.free_stack.clear();
        self.free_stack.extend(
            (1..self.occupants.len())
                .rev()
                .filter(|index| self.occupants[*index].is_none())
                .map(|index| u16::try_from(index).expect("source pool index fits u16")),
        );
        self.replaceable_stack.clear();
        self.replaceable_stack.extend(
            (1..self.occupants.len())
                .rev()
                .filter(|index| {
                    self.replaceable[*index]
                        && self.occupants[*index].is_some()
                        && self.occupants[*index] != Some(SourceOccupant::Reserved)
                })
                .map(|index| u16::try_from(index).expect("source pool index fits u16")),
        );
        self.raw_replaceable_cursor = i32::try_from(self.replaceable_stack.len())
            .expect("replaceable stack length fits i32")
            - 1;
    }

    /// The dying-contact tail literally decrements `dword_0x11e6` after the
    /// marker constructor, even after that constructor already consumed the
    /// last replacement row or failed. When a replacement remains, the
    /// decrement discards that row from subsequent allocation.
    pub(super) fn decrement_replaceable_cursor_after_player_contact(&mut self) {
        if self.raw_replaceable_cursor >= 0 {
            let _ = self.replaceable_stack.pop();
        }
        self.raw_replaceable_cursor = self.raw_replaceable_cursor.wrapping_sub(1);
    }

    pub(super) fn occupant(&self, slot: u16) -> Option<SourceOccupant> {
        self.occupants.get(usize::from(slot)).copied().flatten()
    }

    fn take_replaced_imported_slots(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.replaced_imported_slots)
    }

    fn take_replaced_authored_slots(&mut self) -> Vec<(u16, u16)> {
        std::mem::take(&mut self.replaced_authored_slots)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct BuilderHouseAllocationRollback {
    pub(super) pool: SourcePoolAllocationRollback,
    pub(super) source_slot: SourceSlot,
    pub(super) ambient: Option<Level1AmbientEntity>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct AuthoredAllocation {
    pub(super) authored_index: u16,
    pub(super) kind: u16,
    pub(super) subtype: i16,
    pub(super) activation_group: i16,
    pub(super) word_10: u16,
    pub(super) stage_tag: i16,
    pub(super) parameter_1: u16,
    pub(super) parameter_2: u16,
    pub(super) parameter_3: u16,
    pub(super) position: Position,
    pub(super) source_entity_index: u16,
    pub(super) phase: u8,
    pub(super) state_timer: i16,
    pub(super) consumed: bool,
    pub(super) state: AuthoredAllocationState,
}

pub(super) const fn authored_source_shape(allocation: AuthoredAllocation) -> (u8, u8, u8) {
    let class = allocation.kind as u8;
    let model = allocation.subtype as u8;
    let action = match (class, model) {
        // `AddTerrainModification_50250` starts at action 0x33; the reset
        // projection has already advanced its group-zero rows to action 52.
        (10, 45) => 51,
        _ => model,
    };
    (class, model, action)
}

/// The opening mission's source arena. Slot identity, traversal order and raw
/// record columns change together when an event replaces an occupied address.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MissionSourceArena {
    pub(super) pool: Level1SourcePool,
    /// Durable source `mapEntityIndex`/`oldMapEntity` order used by gameplay
    /// searches including `sub_10780`, `sub_108B0`, and `sub_57390`.
    /// Presentation filtering must never replace this topology.
    pub(super) map_chains: RenderableMapChains,
    /// Membership and traversal links rebuilt once by `UpdateEntities_57730`.
    pub(super) targeting: TargetingSourceLists,
    pub(super) slots: Vec<SourceSlot>,
    pub(super) ids: Box<[u16]>,
    /// Source life for rows whose typed family has yet to be reconstructed.
    pub(super) lives: Box<[i32]>,
    /// Mutable source `dword_0x10` selector consumed by `sub_5FBD0`.
    pub(super) building_indices: Box<[i16]>,
    /// Mutable source `axis_0x9A` used as the child constructor position.
    pub(super) axes: Box<[Position]>,
    /// Authoritative source `word_0x24/word_0x26`: killer/current attacker for
    /// combat actors, house ownership links when written by `sub_57390`.
    pub(super) house_links: Box<[[u16; 2]]>,
    /// Mutable source `word_0x2E` committed only after a successful
    /// `sub_5FBD0` allocation.
    pub(super) class_3_action_states: Box<[i16]>,
}

impl MissionSourceArena {
    pub(super) fn from_reset(
        source_pool: Level1SourcePool,
        slots: &[SourceSlot],
        raw: &[crate::campaign::source_record::RawSourceState],
    ) -> Self {
        Self {
            pool: source_pool,
            map_chains: RenderableMapChains::empty(),
            targeting: TargetingSourceLists::default(),
            slots: slots.to_vec(),
            ids: raw
                .iter()
                .map(|state| state.source_id)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            lives: raw
                .iter()
                .map(|state| state.life)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            building_indices: raw
                .iter()
                .map(|state| state.building_index)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            axes: raw
                .iter()
                .map(|state| state.axis)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            house_links: raw
                .iter()
                .map(|state| [state.word_24, state.word_26])
                .collect::<Vec<_>>()
                .into_boxed_slice(),
            class_3_action_states: raw
                .iter()
                .map(|state| state.word_2e)
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        }
    }

    pub(super) fn allocate_event(
        &mut self,
        occupant: SourceOccupant,
        global_rng: u32,
        death_bursts: &mut Vec<DeathBurst>,
        ambient_entities: &mut [Option<Level1AmbientEntity>],
    ) -> Option<SourceAllocation> {
        let previous = self.pool.next_allocation_rollback()?;
        let allocation = self.pool.allocate_with_kind(occupant)?;
        let slot = allocation.slot;
        debug_assert_eq!(slot, previous.slot);
        if allocation.kind == SourceAllocationKind::Replacement {
            self.targeting.clear_heads();
            self.map_chains.set_map_entity_unlink(slot);
        }
        if matches!(
            previous.previous_occupant,
            Some(SourceOccupant::DeathBurst(_))
        ) {
            death_bursts.retain(|burst| burst.source_entity_index != slot);
        }
        ambient_entities[usize::from(slot)] = None;

        self.slots[usize::from(slot)] = SourceSlot {
            index: slot,
            active: true,
            class: 0,
            model: 0,
            action: 0,
            phase: slot.to_le_bytes()[0],
            entity_rng: slot.wrapping_add(global_rng as u16),
            control_flags: 8,
        };
        self.ids[usize::from(slot)] = slot;
        self.lives[usize::from(slot)] = 0;
        self.building_indices[usize::from(slot)] = 0;
        self.axes[usize::from(slot)] = Position::default();
        self.house_links[usize::from(slot)] = [0; 2];
        self.class_3_action_states[usize::from(slot)] = 0;
        self.targeting.next[usize::from(slot)] = 0;
        Some(allocation)
    }
}

impl Level1MissionState {
    pub fn disable_imported_source_slot(&mut self, source_slot: u16) -> bool {
        let disabled = matches!(
            self.arena.pool.occupants.get(usize::from(source_slot)),
            Some(Some(SourceOccupant::ImportedLive))
        ) && self.arena.pool.disable_slot(source_slot);
        if disabled {
            let record = &mut self.arena.slots[usize::from(source_slot)];
            record.active = false;
            record.control_flags |= SOURCE_DISABLED_FLAG;
        }
        disabled
    }

    pub fn remove_imported_building(&mut self, source_slot: u16) {
        let position = self
            .initial_source_collision_targets
            .iter()
            .find(|target| target.target.entity_index == source_slot)
            .map(|target| target.target.position)
            .or_else(|| {
                self.initial_possession_targets
                    .iter()
                    .find(|target| target.entity_index == source_slot)
                    .map(|target| target.position)
            })
            .or_else(|| {
                self.external_collision_targets
                    .iter()
                    .find(|target| target.entity_index == source_slot)
                    .map(|target| target.position)
            })
            .unwrap_or_default();
        if let Some(target) = self
            .initial_possession_targets
            .iter_mut()
            .find(|target| target.entity_index == source_slot)
        {
            target.active = false;
        }
        if let Some(building) = self
            .possessed_buildings
            .iter_mut()
            .find(|building| building.entity_index == source_slot)
        {
            building.active = false;
        }
        if let Some(target) = self
            .initial_source_collision_targets
            .iter_mut()
            .find(|target| target.target.entity_index == source_slot)
        {
            target.target.active = false;
        }
        if let Some(target) = self
            .external_collision_targets
            .iter_mut()
            .find(|target| target.entity_index == source_slot)
        {
            target.active = false;
        }
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: false,
                x: position.x,
                y: position.y,
            })
            .expect("Level 1 imported building source slot fits the source map");
        let _ = self.disable_imported_source_slot(source_slot);
    }

    /// Drain imported source slots reclaimed by the arena's single ascending
    /// deletion pass. Runtime-owned typed projections (currently Goats) use
    /// this to retire their payload without independently mutating free-stack
    /// order.
    pub fn take_reclaimed_imported_source_slots(&mut self) -> Vec<u16> {
        let mut source_slots = std::mem::take(&mut self.reclaimed_imported_source_slots);
        source_slots.extend(self.arena.pool.take_replaced_imported_slots());
        source_slots
    }

    /// Whether the reset-imported entity still owns this source arena slot.
    ///
    /// Dynamic and authored replacements have typed mission projections, so
    /// presentation clients must stop exposing the stale imported row as soon
    /// as remc2's fallback allocator reuses it.
    #[must_use]
    pub fn imported_source_slot_is_live(&self, source_slot: u16) -> bool {
        self.arena.pool.occupant(source_slot) == Some(SourceOccupant::ImportedLive)
    }

    /// Complete remc2-shaped source arena used by presentation-order and
    /// render-flag gates.
    #[must_use]
    pub fn source_slots(&self) -> &[SourceSlot] {
        &self.arena.slots
    }

    /// Synchronize the mutable fields of a typed imported row back into the
    /// shared source arena. This keeps the arena projection authoritative
    /// while Goat/player payloads remain strongly typed during recovery.
    pub fn sync_imported_source_slot(
        &mut self,
        source_slot: u16,
        active: bool,
        action: u8,
        phase: u8,
        entity_rng: u16,
        control_flags: u32,
    ) {
        if !self.imported_source_slot_is_live(source_slot) {
            return;
        }
        let Some(record) = self.arena.slots.get_mut(usize::from(source_slot)) else {
            return;
        };
        record.active = active;
        record.action = action;
        record.phase = phase;
        record.entity_rng = entity_rng;
        record.control_flags = control_flags;
    }

    pub(super) fn sync_authored_map_entity(
        &mut self,
        source_entity_index: u16,
        position: Position,
        active: bool,
    ) {
        self.arena
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active,
                x: position.x,
                y: position.y,
            })
            .expect("authored Level 1 source slot fits the source map");
    }

    pub(super) fn release_replaced_authored_allocation(
        &mut self,
        authored_index: u16,
        source_entity_index: u16,
    ) {
        if let Some(allocation) = self.authored_allocations.iter_mut().find(|allocation| {
            allocation.authored_index == authored_index
                && allocation.source_entity_index == source_entity_index
        }) {
            allocation.source_entity_index = 0;
            allocation.state = if allocation.consumed {
                AuthoredAllocationState::Released
            } else {
                AuthoredAllocationState::Dormant
            };
        }
        for impact in self.impacts.iter_mut().filter(|impact| {
            impact.source_entity_index == source_entity_index
                && impact.id == (0x8000_0000 | u32::from(authored_index))
        }) {
            impact.active = false;
        }
    }

    pub(super) fn reclaim_authored_slot_immediately(
        &mut self,
        authored_index: u16,
        source_entity_index: u16,
        position: Position,
    ) {
        self.release_replaced_authored_allocation(authored_index, source_entity_index);
        self.authored_houses[usize::from(source_entity_index)] = None;
        self.ambient_entities[usize::from(source_entity_index)] = None;
        if let Some(building) = self
            .possessed_buildings
            .iter_mut()
            .find(|building| building.entity_index == source_entity_index)
        {
            building.active = false;
        }
        self.initial_building_blockers
            .retain(|blocker| blocker.source_entity_index != source_entity_index);
        self.sync_authored_map_entity(source_entity_index, position, false);
        self.arena
            .pool
            .reclaim_slot_immediately(source_entity_index);
        clear_source_record(&mut self.arena.slots[usize::from(source_entity_index)]);
    }

    pub(super) fn mark_allocation_pending_delete(&mut self, authored_index: u16) {
        let source_slot = if let Some(allocation) = self
            .authored_allocations
            .iter_mut()
            .find(|allocation| allocation.authored_index == authored_index)
            && allocation.state == AuthoredAllocationState::Active
        {
            allocation.state = AuthoredAllocationState::PendingDelete;
            allocation.source_entity_index
        } else {
            0
        };
        if source_slot != 0 {
            self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
        }
    }

    pub(super) fn cleanup_pending_allocations(&mut self) {
        for source_slot in self.pending_source_slot_releases.drain(..) {
            self.arena.pool.disable_slot(source_slot);
        }
        for allocation in &mut self.authored_allocations {
            if allocation.state != AuthoredAllocationState::PendingDelete {
                continue;
            }
            if allocation.source_entity_index != 0 {
                self.arena.pool.disable_slot(allocation.source_entity_index);
            }
        }
        self.reclaimed_imported_source_slots.extend(
            self.arena
                .pool
                .occupants
                .iter()
                .zip(self.arena.pool.disabled.iter())
                .enumerate()
                .filter_map(|(index, (occupant, disabled))| {
                    (*disabled && *occupant == Some(SourceOccupant::ImportedLive))
                        .then(|| u16::try_from(index).expect("source pool index fits u16"))
                }),
        );
        let reclaimed = self.arena.pool.reclaim_disabled_ascending();
        for source_slot in reclaimed {
            self.ambient_entities[usize::from(source_slot)] = None;
            self.dynamic_residents[usize::from(source_slot)] = None;
            clear_source_record(&mut self.arena.slots[usize::from(source_slot)]);
        }
        self.multipart_segments.retain(|segment| segment.active);
        self.speed_trails.retain(|trail| trail.active);
        self.castle_associations
            .retain(|association| association.active);
        let active_sphere_slots = self
            .mana_spheres
            .iter()
            .filter(|sphere| sphere.active && !sphere.pending_delete)
            .map(|sphere| sphere.source_entity_index)
            .collect::<Vec<_>>();
        self.mana_sphere_map_chains
            .retain_entities(&active_sphere_slots)
            .expect("qualified mana sphere source slots fit the map chain");
        self.mana_spheres
            .retain(|sphere| sphere.active && !sphere.pending_delete);
        if self
            .mana_carrier
            .as_ref()
            .is_some_and(|carrier| !carrier.active)
        {
            self.mana_carrier = None;
        }
        for allocation in &mut self.authored_allocations {
            if allocation.state != AuthoredAllocationState::PendingDelete {
                continue;
            }
            allocation.source_entity_index = 0;
            allocation.state = if allocation.consumed {
                AuthoredAllocationState::Released
            } else {
                AuthoredAllocationState::Dormant
            };
        }
    }

    pub(super) fn count_alive(&self, kind: Level1ActorKind) -> usize {
        self.actors
            .iter()
            .filter(|actor| actor.kind == kind && actor.active && !actor.collected)
            .count()
    }

    pub(super) fn class_5_model_present_at_turn_start(&self, model: u8) -> bool {
        self.arena.slots.iter().copied().skip(1).any(|record| {
            if !class_5_model_list_member(
                record.active && record.control_flags & SOURCE_DISABLED_FLAG == 0,
                record.class,
                record.model,
                record.action,
                0,
                model,
            ) {
                return false;
            }
            match self.arena.pool.occupant(record.index) {
                Some(SourceOccupant::ImportedLive) => true,
                Some(SourceOccupant::Authored(authored_index)) => self
                    .actors
                    .iter()
                    .find(|actor| actor.authored_index == authored_index)
                    .map_or(true, |actor| {
                        class_5_model_list_member(
                            actor.active,
                            actor.class,
                            actor.model,
                            actor.action,
                            actor.life,
                            model,
                        )
                    }),
                Some(SourceOccupant::Resident { .. }) => {
                    self.dynamic_residents[usize::from(record.index)].is_some_and(|resident| {
                        class_5_model_list_member(
                            resident.active,
                            resident.class,
                            resident.model,
                            resident.action,
                            resident.life,
                            model,
                        )
                    })
                }
                _ => false,
            }
        })
    }

    pub(super) fn allocate_effect_source(
        &mut self,
        occupant: fn(u32) -> SourceOccupant,
    ) -> Option<(u32, u16)> {
        let id = self.next_effect_id;
        let occupant = occupant(id);
        let slot = self.allocate_source_slot(occupant)?;
        bind_dynamic_source_record(&mut self.arena.slots, slot, occupant, self.global_rng);
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        Some((id, slot))
    }

    pub(super) fn allocate_mana_sphere_source(&mut self) -> Option<u16> {
        let slot = self.allocate_source_slot(SourceOccupant::ManaSphere(0))?;
        let occupant = SourceOccupant::ManaSphere(u32::from(slot));
        self.arena.pool.replace_occupant(slot, occupant);
        bind_dynamic_source_record(&mut self.arena.slots, slot, occupant, self.global_rng);
        Some(slot)
    }

    pub(super) fn allocate_mana_carrier_source(&mut self) -> Option<u16> {
        let slot = self.allocate_source_slot(SourceOccupant::ManaCarrier(0))?;
        let occupant = SourceOccupant::ManaCarrier(u32::from(slot));
        self.arena.pool.replace_occupant(slot, occupant);
        bind_dynamic_source_record(&mut self.arena.slots, slot, occupant, self.global_rng);
        Some(slot)
    }

    pub(super) fn allocate_death_burst_source(&mut self) -> Option<u16> {
        let slot = self.allocate_source_slot(SourceOccupant::DeathBurst(0))?;
        let occupant = SourceOccupant::DeathBurst(u32::from(slot));
        self.arena.pool.replace_occupant(slot, occupant);
        bind_dynamic_source_record(&mut self.arena.slots, slot, occupant, self.global_rng);
        Some(slot)
    }

    pub(super) fn allocate_source_slot(&mut self, occupant: SourceOccupant) -> Option<u16> {
        self.allocate_new_event_slot(occupant)
            .map(|allocation| allocation.slot)
    }

    pub(super) fn allocate_new_event_slot(
        &mut self,
        occupant: SourceOccupant,
    ) -> Option<SourceAllocation> {
        let allocation = self.arena.allocate_event(
            occupant,
            self.global_rng,
            &mut self.death_bursts,
            &mut self.ambient_entities,
        )?;
        self.clear_replaced_authored_projections();
        Some(allocation)
    }

    pub(super) fn clear_replaced_ambient_projections(&mut self) {
        for (index, ambient) in self.ambient_entities.iter_mut().enumerate() {
            let Some(entity) = ambient else {
                continue;
            };
            let source_slot = u16::try_from(index).expect("source arena index fits u16");
            let owns_projection = match self.arena.pool.occupant(source_slot) {
                Some(SourceOccupant::Ambient(owner)) => owner == entity.source_entity_index,
                Some(SourceOccupant::Authored(authored_index)) => self
                    .authored_allocations
                    .iter()
                    .find(|allocation| allocation.authored_index == authored_index)
                    .is_some_and(|allocation| {
                        allocation.source_entity_index == source_slot
                            && allocation.state == AuthoredAllocationState::Active
                            && allocation.kind == 10
                            && allocation.subtype == 1
                    }),
                _ => false,
            };
            if !owns_projection {
                *ambient = None;
            }
        }
    }

    pub(super) fn clear_replaced_authored_projections(&mut self) {
        for (source_slot, authored_index) in self.arena.pool.take_replaced_authored_slots() {
            self.release_replaced_authored_allocation(authored_index, source_slot);
            self.authored_houses[usize::from(source_slot)] = None;
            if let Some(building) = self
                .possessed_buildings
                .iter_mut()
                .find(|building| building.entity_index == source_slot)
            {
                building.active = false;
            }
            self.initial_building_blockers
                .retain(|blocker| blocker.source_entity_index != source_slot);
        }
    }
}
