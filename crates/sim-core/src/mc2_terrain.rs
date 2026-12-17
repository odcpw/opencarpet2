use crate::{FlightWorld, Position, Tile};
pub(crate) use sim_definition::terrain_geometry::{
    interpolate_cave, interpolate_cave_legacy, interpolate_ground,
};

pub const MC2_MAP_CELLS: usize = 256 * 256;
pub const REGRESSION_TERRAIN_FRAME_BYTES: usize = 0x70000;

/// Source `sub_48F20` / `sub_48FD0`. The parameters are deliberately kept
/// in source order: the horizontal scan has `height` samples and the vertical
/// scan has `width` samples. Only the rectangle perimeter participates.
pub(crate) fn cave_perimeter_extrema(
    values: &[u8],
    x: u8,
    y: u8,
    width: u16,
    height: u16,
) -> (i32, i32) {
    let mut minimum = 250;
    let mut maximum = 0;
    let mut sample = |x, y| {
        let value = i32::from(values[usize::from(x) + 256 * usize::from(y)]);
        minimum = minimum.min(value);
        maximum = maximum.max(value);
    };
    for column in 0..height {
        let column = x.wrapping_add(column as u8);
        sample(column, y);
        sample(column, y.wrapping_add(width as u8));
    }
    for row in 0..width {
        let row = y.wrapping_add(row as u8);
        sample(x.wrapping_add(height as u8), row);
        sample(x, row);
    }
    (minimum, maximum)
}

/// Source `sub_43C60` uses a fresh local 32-bit stream for every rectangle.
/// Closed cells consume no draw; the second pass recomputes closure after
/// unsigned-byte perturbation. Neither session RNG is advanced here.
pub(crate) fn perturb_cave_ceiling(
    floor: &[u8],
    ceiling: &mut [u8],
    angles: &mut [u8],
    x: u8,
    y: u8,
    width: u16,
    height: u16,
) {
    let mut rng = 37_487_429_u32;
    for row in 0..width {
        for column in 0..height {
            let index = usize::from(x.wrapping_add(column as u8))
                + 256 * usize::from(y.wrapping_add(row as u8));
            if angles[index] & 8 == 0 {
                rng = rng.wrapping_mul(9_377).wrapping_add(9_439);
                ceiling[index] = ceiling[index].wrapping_add((rng % 7) as u8).wrapping_sub(3);
            }
        }
    }
    for row in 0..width {
        for column in 0..height {
            let index = usize::from(x.wrapping_add(column as u8))
                + 256 * usize::from(y.wrapping_add(row as u8));
            if ceiling[index] > floor[index] {
                angles[index] &= 0xf7;
            } else {
                ceiling[index] = floor[index].wrapping_sub(1);
                angles[index] |= 8;
            }
        }
    }
}

/// Owner-data terrain arrays with remc2's exact sampling rules.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mc2Terrain {
    terrain_types: Box<[u8]>,
    ground_heights: Box<[u8]>,
    cave_heights: Option<Box<[u8]>>,
    angle_flags: Box<[u8]>,
}

impl Mc2Terrain {
    /// Construct a provider from the four original 256-by-256 array surfaces.
    ///
    /// # Errors
    ///
    /// Returns an error when any supplied array is not exactly 65,536 bytes.
    pub fn new(
        terrain_types: Vec<u8>,
        ground_heights: Vec<u8>,
        cave_heights: Option<Vec<u8>>,
        angle_flags: Vec<u8>,
    ) -> Result<Self, String> {
        validate_len("terrain types", &terrain_types)?;
        validate_len("ground heights", &ground_heights)?;
        if let Some(cave) = &cave_heights {
            validate_len("cave heights", cave)?;
        }
        validate_len("angle flags", &angle_flags)?;
        Ok(Self {
            terrain_types: terrain_types.into_boxed_slice(),
            ground_heights: ground_heights.into_boxed_slice(),
            cave_heights: cave_heights.map(Vec::into_boxed_slice),
            angle_flags: angle_flags.into_boxed_slice(),
        })
    }

    /// Decode one original `DOSBox` regression terrain block.
    ///
    /// Each frame starts at DOS address `0x2dc4e0` and contains seven
    /// 65,536-byte surfaces. The required offsets are terrain type `0`,
    /// ground `1`, angle/topology `3`, and cave ceiling `4`.
    ///
    /// # Errors
    ///
    /// Returns an error when the sequence is not frame-aligned or the selected
    /// frame does not exist.
    pub fn from_regression_sequence(
        sequence: &[u8],
        frame_index: usize,
        cave_mode: bool,
    ) -> Result<Self, String> {
        if !sequence
            .len()
            .is_multiple_of(REGRESSION_TERRAIN_FRAME_BYTES)
        {
            return Err(format!(
                "terrain sequence length must be a multiple of {REGRESSION_TERRAIN_FRAME_BYTES}, got {}",
                sequence.len()
            ));
        }
        let frame_count = sequence.len() / REGRESSION_TERRAIN_FRAME_BYTES;
        if frame_index >= frame_count {
            return Err(format!(
                "terrain frame index {frame_index} is outside {frame_count} frames"
            ));
        }
        let start = frame_index * REGRESSION_TERRAIN_FRAME_BYTES;
        let frame = &sequence[start..start + REGRESSION_TERRAIN_FRAME_BYTES];
        let surface = |index: usize| {
            let start = index * MC2_MAP_CELLS;
            frame[start..start + MC2_MAP_CELLS].to_vec()
        };
        Self::new(
            surface(0),
            surface(1),
            cave_mode.then(|| surface(4)),
            surface(3),
        )
    }

    #[must_use]
    pub fn terrain_types(&self) -> &[u8] {
        &self.terrain_types
    }

    #[must_use]
    pub fn ground_heights(&self) -> &[u8] {
        &self.ground_heights
    }

    #[must_use]
    pub fn cave_heights(&self) -> Option<&[u8]> {
        self.cave_heights.as_deref()
    }

    #[must_use]
    pub fn angle_map(&self) -> &[u8] {
        &self.angle_flags
    }
}

impl FlightWorld for Mc2Terrain {
    fn ground_height(&self, position: Position) -> i16 {
        wrapping_i16(interpolate_ground(
            &self.ground_heights,
            position.x,
            position.y,
        ))
    }

    fn ceiling_height(&self, position: Position) -> Option<i16> {
        self.cave_heights
            .as_ref()
            .map(|heights| wrapping_i16(interpolate_cave(heights, position.x, position.y)))
    }

    fn material_mask(&self, position: Position) -> u32 {
        material_mask(self.terrain_types[tile_index(tile_for(position))])
    }

    fn terrain_type(&self, position: Position) -> u8 {
        self.terrain_types[tile_index(tile_for(position))]
    }

    fn angle_flags(&self, tile: Tile) -> u8 {
        self.angle_flags[tile_index(tile)]
    }
}

fn validate_len(name: &str, values: &[u8]) -> Result<(), String> {
    if values.len() == MC2_MAP_CELLS {
        Ok(())
    } else {
        Err(format!(
            "{name} must contain {MC2_MAP_CELLS} bytes, got {}",
            values.len()
        ))
    }
}

fn tile_for(position: Position) -> Tile {
    Tile {
        x: position.x.to_be_bytes()[0],
        y: position.y.to_be_bytes()[0],
    }
}

fn tile_index(tile: Tile) -> usize {
    usize::from(tile.x) + usize::from(tile.y) * 256
}

pub(crate) fn material_mask(tile_type: u8) -> u32 {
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

fn wrapping_i16(value: i32) -> i16 {
    let bytes = value.to_le_bytes();
    i16::from_le_bytes([bytes[0], bytes[1]])
}

#[cfg(test)]
mod tests;
