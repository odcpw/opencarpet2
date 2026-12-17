//! MC2 source arena records and ephemeral views used during ordered dispatch.

use crate::Position;

/// Original `struct_byte_0xc_12_15.byte[2] & 2`, used by `sub_49F90` to
/// populate the replaceable-entity fallback stack.
pub const SOURCE_REPLACEABLE_FLAG: u32 = 0x0002_0000;
pub const SOURCE_DISABLED_FLAG: u32 = 0x0000_0400;
pub(crate) const SOURCE_FADING_FLAG: u32 = 0x0000_2000;

/// Source dword_38535 admits these collision candidates regardless of life.
pub(crate) const fn collision_list_member(class: u8, model: u8) -> bool {
    matches!((class, model), (10, 42 | 67 | 78) | (11, 12 | 31))
}

/// Reset-time source fields required to reconstruct remc2's bounded entity
/// arena without treating every occupied slot as an indistinguishable blob.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SourceSlot {
    pub index: u16,
    pub active: bool,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub phase: u8,
    pub entity_rng: u16,
    pub control_flags: u32,
}

/// Reset-time raw fields required by action-51 map-chain effects but kept
/// separate from the compact dispatch tuple.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RawSourceState {
    pub index: u16,
    pub source_id: u16,
    pub life: i32,
    pub building_index: i16,
    pub axis: Position,
    pub word_24: u16,
    pub word_26: u16,
    pub word_2e: i16,
}

impl SourceSlot {
    pub const RECORD_BYTES: usize = 13;

    #[must_use]
    pub const fn replaceable(self) -> bool {
        self.active && self.control_flags & SOURCE_REPLACEABLE_FLAG != 0
    }

    /// Lossless fixed-width encoding of every field consumed by the reset
    /// source arena. The comparator reports typed field names, while this
    /// representation proves that the same comparison is byte-complete.
    #[must_use]
    pub const fn lossless_source_bytes(self) -> [u8; Self::RECORD_BYTES] {
        let index = self.index.to_le_bytes();
        let entity_rng = self.entity_rng.to_le_bytes();
        let control_flags = self.control_flags.to_le_bytes();
        [
            index[0],
            index[1],
            self.active as u8,
            self.class,
            self.model,
            self.action,
            self.phase,
            entity_rng[0],
            entity_rng[1],
            control_flags[0],
            control_flags[1],
            control_flags[2],
            control_flags[3],
        ]
    }
}

pub(crate) fn merged_mana_owner(
    source_slots: &[SourceSlot],
    survivor_owner: u16,
    absorbed_owner: u16,
) -> u16 {
    if survivor_owner == 0 {
        return absorbed_owner;
    }
    if absorbed_owner == 0 || survivor_owner == absorbed_owner {
        return survivor_owner;
    }
    let survivor_class = source_slots
        .get(usize::from(survivor_owner))
        .filter(|owner| owner.active)
        .map_or(0, |owner| owner.class);
    let absorbed_class = source_slots
        .get(usize::from(absorbed_owner))
        .filter(|owner| owner.active)
        .map_or(0, |owner| owner.class);
    match (survivor_class == 10, absorbed_class == 10) {
        (true, false) => absorbed_owner,
        (false, true) | (true, true) => survivor_owner,
        // Distinct Level 1 class-3 owners have equal source max-mana, so the
        // source tie rule selects the absorbed sphere's owner.
        (false, false) => absorbed_owner,
    }
}

pub(crate) fn clear_source_record(record: &mut SourceSlot) {
    record.active = false;
    record.class = 0;
    record.model = 0;
    record.action = 0;
    record.phase = 0;
    record.entity_rng = 0;
    record.control_flags = 0;
}

pub(crate) fn resolved_mana_owner_entity_index(
    source_slots: &[SourceSlot],
    raw_owner_id: i16,
) -> u16 {
    let Ok(owner_entity_index) = u16::try_from(raw_owner_id) else {
        return 0;
    };
    source_slots
        .get(usize::from(owner_entity_index))
        .filter(|owner| owner.active && owner.class == 3)
        .map_or(0, |owner| owner.index)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum SourceEntityAuthority {
    ImportedRecord = 1,
    Player = 2,
    LiveGoat = 3,
    LiveHouse = 4,
    LiveVillager = 5,
    AuthoredActor = 6,
    AuthoredHouse = 7,
    AuthoredAmbient = 8,
    DynamicResident = 9,
}

/// Ephemeral, copy-by-value view of one source-list entity.
///
/// These values are assembled at a turn boundary from the typed authorities
/// and passed to resident dispatch. They are deliberately absent from
/// durable mission state and from every durable hash.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SourceEntityView {
    pub source_entity_index: u16,
    pub source_id: u16,
    pub authority: SourceEntityAuthority,
    pub active: bool,
    pub visible: bool,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub phase: u8,
    pub entity_rng: u16,
    pub control_flags: u32,
    pub position: Position,
    pub max_life: i32,
    pub life: i32,
    pub pending_damage: i32,
    pub pending_attacker: u16,
    /// Source word 0x26, distinct from the owning player relation.
    pub current_attacker: u16,
    pub owner_entity_index: u16,
    pub target_entity_index: u16,
    pub linked_entity_index: u16,
    pub actual_speed: i16,
    pub maximum_speed: i16,
    pub collision_half_width: i16,
    /// Source collision `roll`, used as the Y/depth extent by Builder site
    /// overlap tests. Non-building actors use their symmetric X extent.
    pub collision_half_depth: i16,
    pub collision_vertical_offset: i16,
    pub collision_half_height: i16,
    pub villager_entry_eligible: bool,
    /// Source `fontTypeIndex_0x3D_61` for the class-5/model-12 Builder list.
    /// Action 96 scans this flag without a spatial overlap test.
    pub builder_placement_latch: u8,
}

impl SourceEntityView {
    #[must_use]
    pub const fn imported_record(record: SourceSlot) -> Self {
        Self {
            source_entity_index: record.index,
            source_id: record.index,
            authority: SourceEntityAuthority::ImportedRecord,
            active: record.active,
            visible: record.active,
            class: record.class,
            model: record.model,
            action: record.action,
            phase: record.phase,
            entity_rng: record.entity_rng,
            control_flags: record.control_flags,
            position: Position { x: 0, y: 0, z: 0 },
            max_life: 0,
            life: 0,
            pending_damage: 0,
            pending_attacker: 0,
            current_attacker: 0,
            owner_entity_index: 0,
            target_entity_index: 0,
            linked_entity_index: 0,
            actual_speed: 0,
            maximum_speed: 0,
            collision_half_width: 0,
            collision_half_depth: 0,
            collision_vertical_offset: 0,
            collision_half_height: 0,
            villager_entry_eligible: false,
            builder_placement_latch: 0,
        }
    }
}
