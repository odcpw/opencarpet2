//! Terrain behavior over the session's authoritative geometry planes.

#[cfg(feature = "mc2")]
pub(crate) mod cave_corridors;
pub(crate) mod cave_features;
pub(crate) mod disasters;

/// Row-major footprint centered on the nearest tile, wrapping across map seams.
pub(crate) fn footprint_tiles(position: crate::Position, width: u8, height: u8) -> impl Iterator<Item = (u8, u8)> {
    let x = (position.x.wrapping_add(128) >> 8) as u8;
    let y = (position.y.wrapping_add(128) >> 8) as u8;
    let start_x = x.wrapping_sub(width / 2);
    let start_y = y.wrapping_sub(height / 2);
    (0..height).flat_map(move |row| {
        (0..width).map(move |column| (start_x.wrapping_add(column), start_y.wrapping_add(row)))
    })
}
