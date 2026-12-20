//! Indexed MC2 source missions shared by selection and runtime flow.

include!(concat!(env!("OUT_DIR"), "/mc2_mission_catalog.rs"));

pub(super) const fn map_type(index: u16) -> Option<u8> {
    if index as usize >= ENTRIES.len() {
        return None;
    }
    match ENTRIES[index as usize] {
        Some((_, map_type)) => Some(map_type),
        None => None,
    }
}

pub(super) const fn required_map_type(index: u16) -> u8 {
    match map_type(index) {
        Some(map_type) => map_type,
        None => panic!("missing or invalid MC2 mission catalog entry"),
    }
}
