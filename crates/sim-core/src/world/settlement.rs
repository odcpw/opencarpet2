//! Construction and resident effects exchanged between houses and their source scheduler.

pub use crate::native_world::creatures::settlements::stage::SettlementStageLinks;
use crate::{
    Position,
    house::{HouseState, HouseStepEvent},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettlementEffect {
    HouseLifecycle(HouseStepEvent),
    SyncResidentProjection {
        source_entity_index: u16,
        position: Position,
        active: bool,
    },
    DisableSourceSlot {
        source_entity_index: u16,
    },
    TryEnterResident {
        resident_source_entity_index: u16,
        house_source_entity_index: u16,
    },
    TryEnterVillager {
        resident_source_entity_index: u16,
        house_source_entity_index: u16,
    },
    CreateBuilderHouse {
        house: HouseState,
    },
    InitializeBuilderHouse {
        house: HouseState,
    },
    SetBuilderHouseAction {
        source_entity_index: u16,
        action: u8,
    },
    MissionSound {
        #[cfg(test)]
        audio_site: crate::MissionAudioSite,
        sound_id: u16,
        source_entity_index: u16,
        position: Position,
        random_state: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HouseResidentRequest {
    pub position: Position,
    pub model: u8,
    pub action: u8,
    pub attacker_entity_index: u16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HouseDemolitionCommitEvent {
    ResidentCreated {
        source_entity_index: u16,
        model: u8,
        action: u8,
    },
    XtypeActivated(u8),
    MapChainUnlinked(u16),
    BuildingDisabled(u16),
}

/// Ordered source-visible effects emitted by action 51 around its terrain
/// sweep. These are the literal `sub_57390` and `sub_377A0` side effects, not
/// presentation notifications.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HouseConstructionSourceEffect {
    DrawingDisabled {
        house_entity_index: u16,
        tile: u16,
        source_entity_index: u16,
    },
    ActorKilledAndLinked {
        house_entity_index: u16,
        house_source_id: u16,
        tile: u16,
        source_entity_index: u16,
    },
    ConstructionAllocated {
        house_entity_index: u16,
        parent_entity_index: u16,
        source_entity_index: u16,
        building_index: u8,
    },
    ConstructionAllocationFailed {
        house_entity_index: u16,
        parent_entity_index: u16,
        building_index: u8,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum DynamicResidentKind {
    Archer = 1,
    Builder = 2,
    Villager = 3,
    Trader = 4,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DynamicResidentState {
    pub source_entity_index: u16,
    pub source_id: u16,
    pub kind: DynamicResidentKind,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub position: Position,
    pub max_life: i32,
    pub life: i32,
    pub pending_damage: i32,
    pub pending_attacker: u16,
    pub current_attacker: u16,
    pub kill_credit_entity: u16,
    pub entity_rng: u16,
    pub yaw: i16,
    pub desired_heading: i16,
    pub minimum_speed: i16,
    pub actual_speed: i16,
    pub maximum_speed: i16,
    pub target_entity_index: u16,
    /// Source `word_0x32_50`: another model-4 resident followed by action 35.
    pub linked_entity_index: u16,
    pub stage: SettlementStageLinks,
    pub stage_var_1: i8,
    pub source_byte_39: u8,
    /// Source `playerEntityIndex_0x94_148`, transferred to the death mana.
    pub owner_entity_index: u16,
    pub reset_counter: i32,
    pub mana: i32,
    pub stage_var_2: i8,
    /// Source `fontTypeIndex_0x3D_61`: Builder action 96 sets this after an
    /// accepted site, even when the class-10 allocation fails. Action 97 is
    /// the only ordinary body that clears it.
    pub builder_placement_latch: u8,
    /// Source movement collision latch (`struct_byte_0xc_12_15.byte[2] & 4`).
    pub movement_blocked: bool,
    /// Source death-burst suppression (`struct_byte_0xc_12_15.byte[2] & 0x10`).
    pub suppress_death_burst: bool,
    pub phase: u8,
    pub collision_half_width: i16,
    pub collision_vertical_offset: i16,
    pub collision_half_height: i16,
    pub render_parameter_index: u16,
    pub base_tmap: u16,
    pub render_mode: u8,
    pub logical_height: u16,
    pub active: bool,
    pub visible: bool,
}
