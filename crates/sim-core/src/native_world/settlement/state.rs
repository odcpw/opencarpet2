//! Retained campaign settlement and dolmen state.
use crate::native_world::*;

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SettlementState {
    #[serde(skip)]
    pub(in crate::native_world) house_build_footprints: BTreeMap<u8, CastleBuildFootprint>,
    #[serde(skip)]
    pub(in crate::native_world) house_parameters: BTreeMap<u8, HouseParameter>,

    pub(in crate::native_world) houses: HouseFamily,

    pub(in crate::native_world) villagers: VillagerFamily,

    pub(in crate::native_world) dolmens: Box<[Dolmen]>,

    pub(in crate::native_world) players: Box<[EntitySnapshot]>,

    pub(in crate::native_world) population_census: u32,
}
