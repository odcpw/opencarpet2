//! Fixed-point sampling shared by terrain movement and package validation.

/// Ground clearance for the flight model used by authored packages.
pub const PLAYER_GROUND_CLEARANCE: i16 = 256;

/// Clearance beneath a roof for the flight model used by authored packages.
pub const PLAYER_CEILING_CLEARANCE: i16 = 384;

fn sample(values: &[u8], x: u8, y: u8) -> i32 {
    i32::from(values[usize::from(x) + usize::from(y) * 256])
}

#[allow(clippy::many_single_char_names)]
pub fn interpolate_ground(values: &[u8], x: u16, y: u16) -> i32 {
    let [x_fraction, tile_x] = x.to_le_bytes();
    let [y_fraction, tile_y] = y.to_le_bytes();
    let odd_diagonal = tile_x.wrapping_add(tile_y) & 1 != 0;

    let (point, delta) = if odd_diagonal {
        if y_fraction > y_fraction.wrapping_add(x_fraction) {
            let p1 = sample(values, tile_x, tile_y.wrapping_add(1));
            let p2 = sample(values, tile_x.wrapping_add(1), tile_y.wrapping_add(1));
            let diagonal = i32::from(255 - y_fraction)
                * (sample(values, tile_x.wrapping_add(1), tile_y) - p2)
                + i32::from(x_fraction) * (p2 - p1);
            (p1, diagonal)
        } else {
            let p1 = sample(values, tile_x, tile_y);
            let x_delta =
                i32::from(x_fraction) * (sample(values, tile_x.wrapping_add(1), tile_y) - p1);
            let diagonal = i32::from(y_fraction)
                * (sample(values, tile_x, tile_y.wrapping_add(1)) - p1)
                + x_delta;
            (p1, diagonal)
        }
    } else if x_fraction <= y_fraction {
        let p1 = sample(values, tile_x, tile_y);
        let p2 = sample(values, tile_x, tile_y.wrapping_add(1));
        let diagonal = i32::from(y_fraction) * (p2 - p1)
            + i32::from(x_fraction)
                * (sample(values, tile_x.wrapping_add(1), tile_y.wrapping_add(1)) - p2);
        (p1, diagonal)
    } else {
        let p1 = sample(values, tile_x, tile_y);
        let p2 = sample(values, tile_x.wrapping_add(1), tile_y);
        let diagonal = i32::from(y_fraction)
            * (sample(values, tile_x.wrapping_add(1), tile_y.wrapping_add(1)) - p2)
            + i32::from(x_fraction) * (p2 - p1);
        (p1, diagonal)
    };
    (delta >> 3) + 32 * point
}

#[allow(clippy::many_single_char_names)]
pub fn interpolate_cave(values: &[u8], x: u16, y: u16) -> i32 {
    interpolate_cave_with_east_step(values, x, y, 1)
}

/// Historical replay compatibility for recordings made before the source
/// ceiling sampler's even-triangle X offset was corrected.
pub fn interpolate_cave_legacy(values: &[u8], x: u16, y: u16) -> i32 {
    interpolate_cave_with_east_step(values, x, y, 2)
}

fn interpolate_cave_with_east_step(values: &[u8], x: u16, y: u16, east_step: u8) -> i32 {
    let [x_fraction, tile_x] = x.to_le_bytes();
    let [y_fraction, tile_y] = y.to_le_bytes();
    let odd_diagonal = tile_x.wrapping_add(tile_y) & 1 != 0;

    let (point, delta) = if odd_diagonal {
        if y_fraction > y_fraction.wrapping_add(x_fraction) {
            let p1 = sample(values, tile_x, tile_y.wrapping_add(1));
            let p2 = sample(values, tile_x.wrapping_add(1), tile_y.wrapping_add(1));
            let diagonal = i32::from(255 - y_fraction)
                * (sample(values, tile_x.wrapping_add(1), tile_y) - p2)
                + i32::from(x_fraction) * (p2 - p1);
            (p1, diagonal)
        } else {
            let p1 = sample(values, tile_x, tile_y);
            let p2 = sample(values, tile_x.wrapping_add(1), tile_y);
            let diagonal = i32::from(y_fraction)
                * (sample(values, tile_x, tile_y.wrapping_add(1)) - p1)
                + i32::from(x_fraction) * (p2 - p1);
            (p1, diagonal)
        }
    } else if x_fraction <= y_fraction {
        let p1 = sample(values, tile_x, tile_y);
        let p2 = sample(values, tile_x, tile_y.wrapping_add(1));
        let diagonal = i32::from(y_fraction) * (p2 - p1)
            + i32::from(x_fraction)
                * (sample(values, tile_x.wrapping_add(1), tile_y.wrapping_add(1)) - p2);
        (p1, diagonal)
    } else {
        let p1 = sample(values, tile_x, tile_y);
        // sub_B5D68 increments the source X coordinate once before reading
        // both the east and southeast ceiling samples.
        let p2 = sample(values, tile_x.wrapping_add(east_step), tile_y);
        let diagonal = i32::from(y_fraction)
            * (sample(
                values,
                tile_x.wrapping_add(east_step),
                tile_y.wrapping_add(1),
            ) - p2)
            + i32::from(x_fraction) * (p2 - p1);
        (p1, diagonal)
    };
    (delta >> 3) + 32 * point
}

/// Material flags used by flight and projectile contacts on indexed terrain.
#[must_use]
pub const fn material_mask(tile_type: u8) -> u32 {
    match tile_type {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 0x10,
        5 => 0x20,
        8 => 0x100,
        9 => 0x200,
        10 => 0x10_0000,
        11 => 0x20_0000,
        12 => 0x40_0000,
        13 | 14 => 0,
        15..=20 | 28..=34 => 0x400,
        21 | 22 | 24 => 0x2_0000,
        23 => 0x4_0000,
        25 | 27 => 0x8_0000,
        26 => 0x1_0000,
        _ => 0x80_0000,
    }
}
