//! Indexed 2× terrain sampling using the original atlas address and UV fraction.

pub const TILE_SIZE: usize = 64;
pub const TILE_COUNT: usize = 152;
pub const BANK_BYTES: usize = TILE_COUNT * TILE_SIZE * TILE_SIZE;

/// Resolve the exact source atlas address first. This retains source span
/// termination and cross-tile addressing; only its half-texel selects detail.
#[must_use]
pub fn sample(bank: &[u8], base: usize, source_address: u16, u: i32, v: i32) -> Option<u8> {
    if bank.len() != BANK_BYTES {
        return None;
    }
    let address = base.checked_add(usize::from(source_address))?;
    let x = address % 256;
    let y = address / 256;
    let tile = (y / 32) * 8 + x / 32;
    let sub_x = (x % 32) * 2 + ((u as u32 >> 15) & 1) as usize;
    let sub_y = (y % 32) * 2 + ((v as u32 >> 15) & 1) as usize;
    bank.get(tile * TILE_SIZE * TILE_SIZE + sub_y * TILE_SIZE + sub_x)
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_texels_and_atlas_tile_edges_follow_the_original_address() {
        let mut bank = vec![0; BANK_BYTES];
        for tile in 0..TILE_COUNT {
            for y in 0..64 {
                for x in 0..64 {
                    bank[tile * 4096 + y * 64 + x] = ((tile + x * 3 + y * 7) % 251) as u8;
                }
            }
        }
        assert_eq!(sample(&bank, 0, 0, 0, 0), Some(0));
        assert_eq!(sample(&bank, 0, 0, 1 << 15, 1 << 15), Some(10));
        assert_eq!(sample(&bank, 0, 31, 0, 0), Some(186));
        assert_eq!(sample(&bank, 0, 32, 0, 0), Some(1));
        assert_eq!(sample(&bank, 0, 32 * 256, 0, 0), Some(8));
        assert_eq!(
            sample(&bank, 147_680, 31 * 256 + 31, 0, 0),
            Some(((151 + 62 * 3 + 62 * 7) % 251) as u8)
        );
        assert_eq!(sample(&bank, 147_680, 32 * 256, 0, 0), None);
    }
    #[test]
    fn high_water_samples_before_the_original_shading_and_blend() {
        use crate::mode5_raster::Mode5Vertex;
        use crate::mode26_raster::{
            MODE26_BLEND_OFFSET, NIGHT_TABLES_BYTES,
            visit_mode26_triangle_from_tile_atlas_with_hd_into_framebuffer,
        };
        let vertices = [
            Mode5Vertex {
                x: 0,
                y: 0,
                u: 0,
                v: 0,
                pnt5: 0,
            },
            Mode5Vertex {
                x: 8,
                y: 0,
                u: 8 << 16,
                v: 0,
                pnt5: 0,
            },
            Mode5Vertex {
                x: 0,
                y: 8,
                u: 0,
                v: 8 << 16,
                pnt5: 0,
            },
        ];
        let atlas = vec![13; 152 * 1024];
        let mut tables = vec![0; NIGHT_TABLES_BYTES];
        for i in 0..256 {
            tables[i] = i as u8;
        }
        tables[MODE26_BLEND_OFFSET + 7 * 256 + 5] = 99;
        let mut frame = vec![7; 64];
        let mut seen = Vec::new();
        visit_mode26_triangle_from_tile_atlas_with_hd_into_framebuffer(
            vertices,
            8,
            8,
            &atlas,
            0,
            &tables,
            &mut frame,
            None,
            Some(&vec![5; BANK_BYTES]),
            |p| seen.push(p),
        );
        assert!(!seen.is_empty());
        assert!(
            seen.iter()
                .all(|p| p.sample.source_index == 5 && p.sample.output_index == 99)
        );
        assert!(
            seen.iter()
                .all(|p| frame[p.y as usize * 8 + p.sample.x as usize] == 99)
        );
        let mut stock = vec![7; 64];
        let mut original = Vec::new();
        visit_mode26_triangle_from_tile_atlas_with_hd_into_framebuffer(
            vertices,
            8,
            8,
            &atlas,
            0,
            &tables,
            &mut stock,
            None,
            None,
            |p| original.push(p),
        );
        assert_eq!(seen.len(), original.len());
        assert!(
            original
                .iter()
                .all(|p| p.sample.source_index == 13 && p.sample.output_index == 13)
        );
    }
}
