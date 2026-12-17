// House material lookup blocks in byte-offset order. Each row holds the tile
// IDs for eight corner classifications and expands to sixteen bytes.
const HOUSE_MATERIAL_TILES: [[u8; 8]; 18] = [
    [27, 27, 27, 27, 26, 26, 26, 26],
    [10, 10, 10, 10, 10, 10, 10, 10],
    [11, 11, 11, 11, 11, 11, 11, 11],
    [12, 12, 12, 12, 12, 12, 12, 12],
    [21, 21, 21, 21, 22, 22, 22, 22],
    [0, 0, 0, 0, 24, 24, 24, 24],
    [0, 0, 0, 0, 23, 23, 23, 23],
    [0, 0, 0, 0, 25, 25, 25, 25],
    [16, 16, 16, 16, 15, 15, 15, 15],
    [16, 16, 16, 16, 15, 15, 15, 15],
    [30, 30, 30, 29, 31, 29, 29, 29],
    [30, 30, 30, 30, 29, 29, 29, 29],
    [33, 33, 33, 33, 34, 32, 32, 32],
    [33, 33, 33, 33, 32, 32, 32, 32],
    [19, 19, 19, 19, 20, 18, 18, 18],
    [19, 19, 19, 19, 18, 18, 18, 18],
    [19, 19, 19, 19, 20, 18, 18, 18],
    [33, 33, 33, 33, 32, 32, 32, 32],
];

const fn build_generation_table() -> [u8; 0x120] {
    let orientation = [0x00, 0x50, 0x30, 0x60];
    let mut table = [0; 0x120];
    let mut block = 0;
    while block < HOUSE_MATERIAL_TILES.len() {
        let mut corner = 0;
        while corner < HOUSE_MATERIAL_TILES[block].len() {
            let tile = HOUSE_MATERIAL_TILES[block][corner];
            let offset = block * 16 + corner * 2;
            // A zero tile has no orientation.
            if tile != 0 {
                table[offset] = tile;
                table[offset + 1] = orientation[corner % orientation.len()];
            }
            corner += 1;
        }
        block += 1;
    }
    table
}

pub(super) fn terrain_generation_table() -> &'static [u8; 0x120] {
    static TABLE: [u8; 0x120] = build_generation_table();
    &TABLE
}

// Tiles 35 onward, in tile ID order. Corners run clockwise from the
// tile origin. Topology lookup uses the first matching tile and orientation.
const SLOPE_CORNERS: [[i8; 4]; 113] = [
    [6, 0, 1, 4],
    [1, 1, 0, 0],
    [1, 0, 0, 0],
    [1, 0, 1, 0],
    [0, 1, 1, 1],
    [6, 6, 4, 4],
    [6, 4, 6, 4],
    [6, 4, 6, 6],
    [4, 6, 4, 4],
    [4, 4, 0, 0],
    [4, 0, 0, 0],
    [0, 4, 4, 4],
    [0, 4, 0, 4],
    // Tile 48
    [1, 3, 3, 3],
    [1, 3, 1, 3],
    [3, 1, 1, 1],
    [1, 1, 3, 3],
    [5, 1, 1, 1],
    [1, 1, 5, 5],
    [1, 5, 1, 5],
    [1, 5, 5, 5],
    [2, 5, 2, 5],
    [5, 2, 2, 2],
    [2, 5, 5, 5],
    [5, 5, 2, 2],
    [4, 4, 3, 3],
    [4, 3, 3, 3],
    [3, 4, 3, 4],
    [3, 4, 4, 4],
    // Tile 64
    [4, 5, 5, 5],
    [5, 4, 4, 4],
    [5, 4, 5, 4],
    [4, 4, 5, 5],
    [1, 2, 1, 2],
    [2, 1, 1, 1],
    [1, 2, 2, 2],
    [1, 1, 2, 2],
    [4, 1, 1, 1],
    [1, 4, 1, 4],
    [1, 4, 4, 4],
    [1, 1, 4, 4],
    [1, 6, 1, 1],
    [6, 6, 1, 1],
    [6, 1, 6, 1],
    [6, 1, 6, 6],
    // Tile 80
    [6, 6, 0, 0],
    [6, 0, 6, 0],
    [6, 0, 6, 6],
    [0, 6, 0, 0],
    [2, 1, 5, 1],
    [1, 1, 5, 2],
    [5, 1, 5, 2],
    [2, 1, 2, 5],
    [2, 2, 1, 5],
    [5, 5, 1, 2],
    [3, 3, 4, 1],
    [4, 3, 4, 1],
    [1, 1, 4, 3],
    [1, 4, 4, 3],
    [3, 4, 3, 1],
    [1, 3, 1, 4],
    // Tile 96
    [1, 6, 4, 6],
    [1, 6, 1, 4],
    [1, 6, 6, 4],
    [1, 4, 6, 4],
    [1, 6, 4, 1],
    [1, 6, 4, 4],
    [6, 4, 0, 4],
    [0, 4, 6, 6],
    [0, 4, 0, 6],
    [0, 0, 4, 6],
    [0, 6, 4, 4],
    [6, 0, 6, 4],
    [6, 0, 6, 1],
    [1, 0, 6, 0],
    [1, 6, 0, 0],
    [1, 6, 6, 0],
    // Tile 112
    [1, 6, 1, 0],
    [1, 1, 0, 6],
    [1, 0, 4, 0],
    [1, 4, 0, 4],
    [1, 4, 0, 0],
    [1, 1, 4, 0],
    [4, 1, 0, 4],
    [1, 4, 1, 0],
    [1, 5, 5, 4],
    [4, 5, 4, 1],
    [1, 1, 4, 5],
    [1, 5, 4, 5],
    [1, 4, 1, 5],
    [1, 4, 4, 5],
    [1, 6, 0, 4],
    [6, 1, 0, 4],
    // Tile 128
    [6, 6, 5, 5],
    [6, 5, 6, 5],
    [6, 5, 6, 6],
    [5, 6, 5, 5],
    [6, 6, 3, 3],
    [6, 3, 6, 3],
    [6, 3, 6, 6],
    [3, 6, 3, 3],
    [1, 5, 5, 6],
    [6, 5, 6, 1],
    [1, 1, 6, 5],
    [1, 5, 6, 5],
    [1, 6, 1, 5],
    [1, 6, 6, 5],
    [1, 3, 3, 6],
    [6, 3, 6, 1],
    // Tile 144
    [1, 1, 6, 3],
    [1, 3, 6, 3],
    [1, 6, 1, 3],
    [1, 6, 6, 3],
];

const fn build_corner_catalog() -> [[i8; 4]; 148] {
    // Tiles 7 through 34 have no slope profile.
    let mut catalog = [[-1; 4]; 148];
    let mut height = 0;
    while height < 7 {
        catalog[height] = [height as i8; 4];
        height += 1;
    }

    let mut slope = 0;
    while slope < SLOPE_CORNERS.len() {
        catalog[35 + slope] = SLOPE_CORNERS[slope];
        slope += 1;
    }
    catalog
}

pub(super) fn terrain_corner_catalog() -> &'static [[i8; 4]; 148] {
    static CATALOG: [[i8; 4]; 148] = build_corner_catalog();
    &CATALOG
}

#[cfg(test)]
mod tests {
    use super::{terrain_corner_catalog, terrain_generation_table};
    use sha2::{Digest, Sha256};

    #[test]
    fn terrain_topology_matches_legacy_bytes() {
        // Goldens captured from the previous Rust accessors. The catalog is
        // serialized in tile ID and corner order with signed bytes intact.
        let generation = Sha256::digest(terrain_generation_table());
        assert_eq!(
            format!("{generation:x}"),
            "fc61dd2921aa0c1b702dedc791b63792f1df278f2ae9fa9a76002f5dde29097a",
            "288-byte terrain generation table"
        );

        let mut catalog = Sha256::new();
        for corners in terrain_corner_catalog() {
            catalog.update(corners.map(i8::cast_unsigned));
        }
        let catalog = catalog.finalize();
        assert_eq!(
            format!("{catalog:x}"),
            "fe4b31e408c3ab04ab64b5d5d1dff39d20e5b5eaecda67146b239f80528f04fe",
            "148 four-corner terrain catalog entries"
        );
    }
}
