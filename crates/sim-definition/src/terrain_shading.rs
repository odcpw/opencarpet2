//! Indexed terrain shading shared by authored height edits and live terrain.

use crate::authored_world::AuthoredTerrain;

/// Shade a vertex from the two neighboring heights along the light diagonal.
pub fn diagonal_shade(up_left: u8, down_right: u8, daylight: bool) -> u8 {
    let raw = up_left.wrapping_sub(down_right).wrapping_add(32) as i8;
    let shade = if raw > 40 {
        40 + (raw & 7)
    } else if raw >= 28 {
        raw
    } else {
        28 + (raw & 3)
    };
    if daylight {
        shade as u8
    } else {
        (64 - shade) as u8
    }
}

pub(crate) fn refresh_edited_shading(
    terrain: &mut AuthoredTerrain,
    base_ground: &[u8],
    daylight: bool,
) {
    let index = |x: u8, y: u8| usize::from(u16::from_le_bytes([x, y]));
    for (cell, (&before, &after)) in base_ground.iter().zip(terrain.ground.iter()).enumerate() {
        if before == after {
            continue;
        }
        let [x, y] = (cell as u16).to_le_bytes();
        // Each changed height contributes to exactly two vertices on the light
        // diagonal. Evaluate them against the final, combined edited plane.
        let shade = terrain
            .shade
            .get_or_insert_with(|| vec![32; base_ground.len()].into_boxed_slice());
        shade[index(x.wrapping_sub(1), y.wrapping_sub(1))] = diagonal_shade(
            terrain.ground[index(x.wrapping_sub(2), y.wrapping_sub(2))],
            after,
            daylight,
        );
        shade[index(x.wrapping_add(1), y.wrapping_add(1))] = diagonal_shade(
            after,
            terrain.ground[index(x.wrapping_add(2), y.wrapping_add(2))],
            daylight,
        );
    }
}
