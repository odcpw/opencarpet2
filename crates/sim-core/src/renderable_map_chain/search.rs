//! Ordered map-chain search using the MC2 SEARCH.DAT offsets.

use crate::Position;
use crate::renderable_map_chain::RenderableMapChains;

/// Exact decompressed owner `DATA/SEARCH.DAT` bitmap, represented row-major.
///
/// Pinned remc2 `sub_101C0` groups equal byte values in class order while
/// retaining this row-major order. The owner archive has SHA-256
/// `bd27506ad2896a334bba762e3416760e6bd9756ade395a766faee436bac1a632`.
pub(crate) const SEARCH_DAT_CLASS_HEX: &str = concat!(
    "fefefefefefefefefefefefe0f0f0f0f0f0f0f0ffefefefefefefefefefefefe",
    "fefefefefefefefefe0f0f0f0e0e0e0e0e0e0e0e0f0f0ffefefefefefefefefe",
    "fefefefefefefefe0f0e0e0e0d0d0d0d0d0d0d0d0e0e0e0ffefefefefefefefe",
    "fefefefefefe0f0f0e0d0d0d0c0c0c0c0c0c0c0c0d0d0d0e0f0ffefefefefefe",
    "fefefefefe0f0e0e0d0d0c0c0b0b0b0b0b0b0b0b0c0c0d0d0e0e0ffefefefefe",
    "fefefefe0f0e0e0d0c0c0b0b0a0a0a0a0a0a0a0a0b0b0c0c0d0e0e0ffefefefe",
    "fefefe0f0e0e0d0c0c0b0a0a0a0909090909090a0a0a0b0c0c0d0e0e0ffefefe",
    "fefefe0f0e0d0c0b0b0a0a090908080808080809090a0a0b0b0c0d0e0ffefefe",
    "fefe0f0e0d0c0c0b0a09090808070707070707080809090a0b0c0c0d0e0ffefe",
    "fe0f0e0d0d0c0b0a090908070706060606060607070809090a0b0c0d0d0e0ffe",
    "fe0f0e0d0c0b0a0a090807070605050505050506070708090a0a0b0c0d0e0ffe",
    "fe0f0e0d0c0b0a0908070706050504040404050506070708090a0b0c0d0e0ffe",
    "0f0e0d0c0b0a0a0908070605040403030303040405060708090a0a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050504030202020203040505060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050403020101010102030405060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050403020100000102030405060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050403020100000102030405060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050403020101010102030405060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a09080706050504030202020203040505060708090a0b0c0d0e0f",
    "0f0e0d0c0b0a0a0908070605040403030303040405060708090a0a0b0c0d0e0f",
    "fe0f0e0d0c0b0a0908070706050504040404050506070708090a0b0c0d0e0ffe",
    "fe0f0e0d0c0b0a0a090807070605050505050506070708090a0a0b0c0d0e0ffe",
    "fe0f0e0d0d0c0b0a090908070706060606060607070809090a0b0c0d0d0e0ffe",
    "fefe0f0e0d0c0c0b0a09090808070707070707080809090a0b0c0c0d0e0ffefe",
    "fefefe0f0e0d0c0b0b0a0a090908080808080809090a0a0b0b0c0d0e0ffefefe",
    "fefefe0f0e0e0d0c0c0b0a0a0a0909090909090a0a0a0b0c0c0d0e0e0ffefefe",
    "fefefefe0f0e0e0d0c0c0b0b0a0a0a0a0a0a0a0a0b0b0c0c0d0e0e0ffefefefe",
    "fefefefefe0f0e0e0d0d0c0c0b0b0b0b0b0b0b0b0c0c0d0d0e0e0ffefefefefe",
    "fefefefefefe0f0f0e0d0d0d0c0c0c0c0c0c0c0c0d0d0d0e0f0ffefefefefefe",
    "fefefefefefefefe0f0e0e0e0d0d0d0d0d0d0d0d0e0e0e0ffefefefefefefefe",
    "fefefefefefefefefe0f0f0f0e0e0e0e0e0e0e0e0f0f0ffefefefefefefefefe",
    "fefefefefefefefefefefefe0f0f0f0f0f0f0f0ffefefefefefefefefefefefe",
);

pub(crate) fn source_map_search_slots(
    map_chains: &RenderableMapChains,
    position: Position,
    offsets: &[(i8, i8)],
) -> Vec<u16> {
    // `sub_10780` and `sub_108B0` promote the addition, shift, then narrow the
    // terrain lookup to one byte.
    let tile_x = ((u32::from(position.x) + 128) >> 8) as u8;
    let tile_y = ((u32::from(position.y) + 128) >> 8) as u8;
    let mut slots = Vec::new();
    for &(delta_x, delta_y) in offsets {
        slots.extend(map_chains.entity_chain(
            tile_x.wrapping_add_signed(delta_x),
            tile_y.wrapping_add_signed(delta_y),
        ));
    }
    slots
}

pub(crate) const fn search_dat_hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => 0xff,
    }
}

const fn search_class_at(index: usize) -> u8 {
    let encoded = SEARCH_DAT_CLASS_HEX.as_bytes();
    (search_dat_hex_nibble(encoded[index * 2]) << 4) | search_dat_hex_nibble(encoded[index * 2 + 1])
}

const fn cell_offset(index: usize) -> (i8, i8) {
    ((index % 32) as i8 - 15, (index / 32) as i8 - 15)
}

/// The frequently used two-class collision walk, in original search order.
pub(crate) const CLASS_0_AND_1_OFFSETS: [(i8, i8); 16] = {
    let mut offsets = [(0, 0); 16];
    let mut count = 0;
    let mut class = 0;
    while class <= 1 {
        let mut index = 0;
        while index < 1024 {
            if search_class_at(index) == class {
                offsets[count] = cell_offset(index);
                count += 1;
            }
            index += 1;
        }
        class += 1;
    }
    assert!(count == offsets.len());
    offsets
};

pub(crate) fn source_search_offsets(max_class: u8) -> Vec<(i8, i8)> {
    offsets_for_classes(0..=max_class, 0)
}

pub(crate) fn offsets_for_classes(
    classes: std::ops::RangeInclusive<u8>,
    capacity: usize,
) -> Vec<(i8, i8)> {
    let mut offsets = Vec::with_capacity(capacity);
    for search_class in classes {
        for index in 0..1_024 {
            if search_class_at(index) == search_class {
                offsets.push(cell_offset(index));
            }
        }
    }
    offsets
}
