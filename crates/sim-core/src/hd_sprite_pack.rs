//! Optional indexed sprite pixels for the original high-resolution scene.
//!
//! A frame is eligible only when its selector, extent and live indexed pixels
//! match a retained original. Geometry and palette always come from the game.

use serde::Deserialize;
use sha2::{Digest, Sha256};
pub use sim_definition::visual_pack::{BankDescriptor as VisualBankDescriptor, VisualPack};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
};

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    world: BTreeMap<String, WorldReceipt>,
}

#[derive(Deserialize)]
struct WorldReceipt {
    path: String,
    output_sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Frame {
    width: u16,
    height: u16,
    original: Box<[u8]>,
    enhanced: Box<[u8]>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HdSpritePack {
    frames: BTreeMap<u16, Vec<Frame>>,
    ordinal_frames: HashMap<String, HashMap<(u16, u16), Frame>>,
}

impl HdSpritePack {
    /// Load the three original environment banks from a generated pack root.
    pub fn load_dir(root: impl AsRef<Path>) -> Result<Self, String> {
        let mut pack = Self::default();
        let v2 = root.as_ref().join("pack.json");
        if v2.is_file() {
            let manifest = VisualPack::read(&v2)?;
            for (name, bank) in &manifest.banks.tmap {
                if let Some(layer) = &bank.indexed {
                    pack.add_ordinal_file_scaled(
                        name,
                        &layer.read_verified(root.as_ref())?,
                        layer.tile_size,
                    )?;
                }
            }
            return Ok(pack);
        }
        let manifest_path = root.as_ref().join("manifest.json");
        let manifest = fs::read(&manifest_path)
            .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
        let receipt: Manifest = serde_json::from_slice(&manifest)
            .map_err(|error| format!("invalid sprite pack manifest: {error}"))?;
        if receipt.schema != "mc2-owner-scale2x/v1" {
            return Err("unsupported sprite pack schema".into());
        }
        for bank in 0..3 {
            let key = format!("TMAPS{bank}-0");
            let expected_path = format!("world/{key}.scale2x.bin");
            let expected = receipt
                .world
                .get(&key)
                .ok_or_else(|| format!("missing {key} receipt"))?;
            if expected.path != expected_path {
                return Err(format!("invalid {key} receipt path"));
            }
            let path = root.as_ref().join(expected_path);
            let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            if format!("{:x}", Sha256::digest(&bytes)) != expected.output_sha256 {
                return Err(format!("{}: sprite pack hash mismatch", path.display()));
            }
            pack.add_file(&bytes)
                .map_err(|error| format!("{}: {error}", path.display()))?;
        }
        Ok(pack)
    }

    /// V2 records contain selector, frame ordinal, source width and height,
    /// followed by 2x indexed pixels. No source-pixel comparisons are needed.
    pub fn add_ordinal_file(&mut self, bank: &str, bytes: &[u8]) -> Result<(), String> {
        self.add_ordinal_file_scaled(bank, bytes, 64)
    }

    /// Read 2x or 4x records and retain a 2x nearest-neighbor representation.
    pub fn add_ordinal_file_scaled(
        &mut self,
        bank: &str,
        bytes: &[u8],
        tile_size: u16,
    ) -> Result<(), String> {
        let scale = match tile_size {
            64 => 2usize,
            128 => 4usize,
            _ => return Err("unsupported indexed sprite tile size".into()),
        };
        if bytes.len() < 12 || &bytes[..8] != b"MC2HDW2\0" {
            return Err("invalid ordinal sprite pack header".into());
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let mut offset = 12usize;
        let mut records = HashMap::new();
        for _ in 0..count {
            let h = bytes
                .get(offset..offset.checked_add(8).ok_or("sprite header overflow")?)
                .ok_or("truncated sprite header")?;
            let selector = u16::from_le_bytes([h[0], h[1]]);
            let ordinal = u16::from_le_bytes([h[2], h[3]]);
            let width = u16::from_le_bytes([h[4], h[5]]);
            let height = u16::from_le_bytes([h[6], h[7]]);
            if width == 0
                || height == 0
                || width.checked_mul(2).is_none()
                || height.checked_mul(2).is_none()
            {
                return Err("invalid sprite extent".into());
            }
            offset += 8;
            let size = usize::from(width)
                .checked_mul(usize::from(height))
                .and_then(|n| n.checked_mul(scale * scale))
                .ok_or("sprite size overflow")?;
            let end = offset.checked_add(size).ok_or("sprite size overflow")?;
            let pixels = bytes.get(offset..end).ok_or("truncated sprite pixels")?;
            let enhanced: Box<[u8]> = if scale == 4 {
                let source_width = usize::from(width) * 4;
                let output_width = usize::from(width) * 2;
                let output_height = usize::from(height) * 2;
                (0..output_height)
                    .flat_map(|y| {
                        (0..output_width).map(move |x| pixels[y * 2 * source_width + x * 2])
                    })
                    .collect::<Vec<_>>()
                    .into_boxed_slice()
            } else {
                pixels.into()
            };
            if records
                .insert(
                    (selector, ordinal),
                    Frame {
                        width,
                        height,
                        original: Box::default(),
                        enhanced,
                    },
                )
                .is_some()
                || self
                    .ordinal_frames
                    .get(bank)
                    .is_some_and(|frames| frames.contains_key(&(selector, ordinal)))
            {
                return Err("duplicate sprite ordinal".into());
            }
            offset = end;
        }
        if offset != bytes.len() {
            return Err("trailing sprite pack bytes".into());
        }
        self.ordinal_frames
            .entry(bank.to_owned())
            .or_default()
            .extend(records);
        Ok(())
    }

    /// Resolve a v2 bank against the scene's original frames for the existing
    /// pixel-matching compositor. The original pixels also prevent replacements
    /// from being applied to unrelated authored sprite overrides.
    pub fn for_source_bank(
        &self,
        bank: &str,
        source: &crate::source_sprite_tmap::SourceSpriteTmapBank,
    ) -> Result<Self, String> {
        if self.ordinal_frames.is_empty() {
            return Ok(self.clone());
        }
        let mut bound = Self::default();
        let Some(records) = self.ordinal_frames.get(bank) else {
            return Ok(bound);
        };
        let payloads = source.decoded_payloads();
        let mut selectors = records
            .keys()
            .map(|(selector, _)| *selector)
            .collect::<Vec<_>>();
        selectors.sort_unstable();
        selectors.dedup();
        for selector in selectors {
            let Some(frame) = source.frame(selector) else {
                continue;
            };
            let mut pixels = frame.pixels.to_vec();
            let payload = payloads.get(usize::from(selector));
            let mut cursor =
                u32::try_from(6 + pixels.len()).map_err(|_| "sprite cursor overflow")?;
            let count = if let Some(data) = payload {
                if data.len() >= 6 && sim_ss2_tmap::read_u16(data, 0, "TMAP flags")? & 1 != 0 {
                    usize::from(sim_ss2_tmap::read_u16(
                        data,
                        cursor as usize,
                        "TMAP frame count",
                    )?)
                } else {
                    0
                }
            } else {
                0
            };
            for ordinal in 0..=count {
                if let Some(enhanced) = u16::try_from(ordinal)
                    .ok()
                    .and_then(|n| records.get(&(selector, n)))
                {
                    if enhanced.width == frame.width && enhanced.height == frame.height {
                        bound.frames.entry(selector).or_default().push(Frame {
                            width: frame.width,
                            height: frame.height,
                            original: pixels.clone().into_boxed_slice(),
                            enhanced: enhanced.enhanced.clone(),
                        });
                    }
                }
                if ordinal < count {
                    let data = payload.expect("animation payload exists");
                    cursor = sim_ss2_tmap::apply_ss2_delta(
                        data,
                        &mut pixels,
                        "visual pack",
                        selector,
                        frame.width,
                        frame.height,
                        cursor,
                        data.len(),
                    )?;
                }
            }
        }
        Ok(bound)
    }

    /// Look up a v2 frame by its source animation ordinal in constant time.
    pub fn pixels_by_ordinal(
        &self,
        bank: &str,
        selector: u16,
        ordinal: usize,
        width: u16,
        height: u16,
    ) -> Option<&[u8]> {
        let frame = self
            .ordinal_frames
            .get(bank)?
            .get(&(selector, u16::try_from(ordinal).ok()?))?;
        (frame.width == width && frame.height == height).then_some(frame.enhanced.as_ref())
    }

    /// V2 banks use ordinals exclusively. Legacy banks retain pixel matching.
    pub fn pixels_with_ordinal(
        &self,
        bank: &str,
        selector: u16,
        ordinal: usize,
        width: u16,
        height: u16,
        original: &[u8],
    ) -> Option<&[u8]> {
        if self.ordinal_frames.contains_key(bank) {
            self.pixels_by_ordinal(bank, selector, ordinal, width, height)
        } else {
            self.pixels(selector, width, height, original)
        }
    }

    pub(crate) fn add_file(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() < 12 || &bytes[..8] != b"MC2HDW1\0" {
            return Err("invalid sprite pack header".into());
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let mut offset = 12usize;
        for _ in 0..count {
            let header = bytes
                .get(offset..offset.saturating_add(6))
                .ok_or("truncated sprite record header")?;
            let selector = u16::from_le_bytes([header[0], header[1]]);
            let width = u16::from_le_bytes([header[2], header[3]]);
            let height = u16::from_le_bytes([header[4], header[5]]);
            let doubled_width = width
                .checked_mul(2)
                .filter(|value| *value != 0)
                .ok_or("invalid sprite width")?;
            let doubled_height = height
                .checked_mul(2)
                .filter(|value| *value != 0)
                .ok_or("invalid sprite height")?;
            let extent = usize::from(width) * usize::from(height);
            let enhanced_extent = usize::from(doubled_width) * usize::from(doubled_height);
            offset += 6;
            let end = offset
                .checked_add(extent)
                .and_then(|n| n.checked_add(enhanced_extent))
                .ok_or("sprite record extent overflow")?;
            let data = bytes
                .get(offset..end)
                .ok_or("truncated sprite record pixels")?;
            self.frames.entry(selector).or_default().push(Frame {
                width,
                height,
                original: data[..extent].into(),
                enhanced: data[extent..].into(),
            });
            offset = end;
        }
        if offset != bytes.len() {
            return Err("trailing sprite pack bytes".into());
        }
        Ok(())
    }

    pub(crate) fn pixels(
        &self,
        selector: u16,
        width: u16,
        height: u16,
        original: &[u8],
    ) -> Option<&[u8]> {
        self.frames
            .get(&selector)?
            .iter()
            .find(|frame| {
                frame.width == width
                    && frame.height == height
                    && frame.original.as_ref() == original
            })
            .map(|frame| frame.enhanced.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinal_lookup_selects_frame_without_pixel_scan() {
        let mut bytes = b"MC2HDW2\0\x02\0\0\0".to_vec();
        bytes.extend_from_slice(&[7, 0, 0, 0, 1, 0, 1, 0, 1, 1, 1, 1]);
        bytes.extend_from_slice(&[7, 0, 1, 0, 1, 0, 1, 0, 2, 2, 2, 2]);
        let mut pack = HdSpritePack::default();
        pack.add_ordinal_file("TMAPS0-0", &bytes).unwrap();
        assert_eq!(
            pack.pixels_by_ordinal("TMAPS0-0", 7, 1, 1, 1),
            Some(&[2, 2, 2, 2][..])
        );
        assert_eq!(pack.pixels_by_ordinal("TMAPS0-0", 7, 2, 1, 1), None);
        assert_eq!(pack.pixels_by_ordinal("TMAPS0-0", 7, 1, 2, 1), None);
        assert!(pack.pixels(7, 1, 1, &[2]).is_none());
        assert_eq!(
            pack.pixels_with_ordinal("TMAPS0-0", 7, 1, 1, 1, &[99]),
            Some(&[2, 2, 2, 2][..])
        );
        assert_eq!(pack.pixels_with_ordinal("TMAPS0-0", 7, 2, 1, 1, &[2]), None);
        assert!(pack.add_ordinal_file("TMAPS0-0", &bytes).is_err());
    }
    #[test]
    fn matches_live_pixels_and_rejects_incomplete_pack() {
        let mut bytes = b"MC2HDW1\0\x01\0\0\0".to_vec();
        bytes.extend_from_slice(&[7, 0, 2, 0, 1, 0, 0, 9]);
        bytes.extend_from_slice(&[0, 0, 9, 9, 0, 0, 9, 9]);
        let mut pack = HdSpritePack::default();
        pack.add_file(&bytes).unwrap();
        assert_eq!(pack.pixels(7, 2, 1, &[0, 9]), Some(&bytes[20..]));
        assert_eq!(
            pack.pixels_with_ordinal("TMAPS0-0", 7, 3, 2, 1, &[0, 9]),
            Some(&bytes[20..])
        );
        assert_eq!(pack.pixels(7, 2, 1, &[9, 0]), None);
        assert_eq!(pack.pixels(8, 2, 1, &[0, 9]), None);
        assert_eq!(pack.pixels(7, 1, 2, &[0, 9]), None);
        assert!(
            HdSpritePack::default()
                .add_file(&bytes[..bytes.len() - 1])
                .is_err()
        );
        bytes.push(0);
        assert!(HdSpritePack::default().add_file(&bytes).is_err());
    }
}

#[cfg(test)]
mod scaled_tests {
    use super::*;

    #[test]
    fn ordinal_bank_binds_live_static_and_animated_pixels() {
        use crate::source_sprite_tmap::{SourceSpriteTmapBank, SourceSpriteTmapFrame};
        let mut payload = vec![1, 0, 2, 0, 1, 0, 1, 2, 1, 0, 30, 0, 0, 0];
        payload.extend_from_slice(&30_u32.to_le_bytes());
        payload.extend_from_slice(&0xf1fa_u16.to_le_bytes());
        payload.extend_from_slice(&1_u16.to_le_bytes());
        payload.extend_from_slice(&[0; 8]);
        payload.extend_from_slice(&14_u32.to_le_bytes());
        payload.extend_from_slice(&7_u16.to_le_bytes());
        payload.extend_from_slice(&1_u16.to_le_bytes());
        payload.extend_from_slice(&1_u16.to_le_bytes());
        payload.extend_from_slice(&[0, 1, 3, 4]);
        let source = SourceSpriteTmapBank::new(vec![SourceSpriteTmapFrame {
            selector: 0,
            width: 2,
            height: 1,
            pixels: vec![1, 2].into_boxed_slice(),
        }])
        .unwrap()
        .with_decoded_payloads(vec![payload.into_boxed_slice()]);
        let mut bytes = b"MC2HDW2\0\x02\0\0\0".to_vec();
        for (ordinal, color) in [(0, 7), (1, 8)] {
            bytes.extend_from_slice(&[0, 0, ordinal, 0, 2, 0, 1, 0]);
            bytes.extend_from_slice(&[color; 8]);
        }
        let mut pack = HdSpritePack::default();
        pack.add_ordinal_file("TMAPS1-0", &bytes).unwrap();
        let bound = pack.for_source_bank("TMAPS1-0", &source).unwrap();
        assert_eq!(bound.pixels(0, 2, 1, &[1, 2]), Some(&[7; 8][..]));
        assert_eq!(bound.pixels(0, 2, 1, &[3, 4]), Some(&[8; 8][..]));
        assert_eq!(bound.pixels(0, 2, 1, &[9, 9]), None);
        assert_eq!(
            pack.for_source_bank("TMAPS0-0", &source)
                .unwrap()
                .pixels(0, 2, 1, &[1, 2]),
            None
        );
    }

    #[test]
    fn four_times_ordinal_records_downsample_and_validate() {
        let mut bytes = b"MC2HDW2\0\x02\0\0\0".to_vec();
        bytes.extend_from_slice(&[7, 0, 0, 0, 1, 0, 1, 0]);
        bytes.extend_from_slice(&[0, 9, 1, 9, 9, 9, 9, 9, 2, 9, 3, 9, 9, 9, 9, 9]);
        bytes.extend_from_slice(&[7, 0, 1, 0, 1, 0, 1, 0]);
        bytes.extend_from_slice(&[8; 16]);
        let mut pack = HdSpritePack::default();
        pack.add_ordinal_file_scaled("TMAPS0-0", &bytes, 128)
            .unwrap();
        assert_eq!(
            pack.pixels_by_ordinal("TMAPS0-0", 7, 0, 1, 1),
            Some(&[0, 1, 2, 3][..])
        );
        assert_eq!(
            pack.pixels_by_ordinal("TMAPS0-0", 7, 1, 1, 1),
            Some(&[8; 4][..])
        );
        assert!(
            HdSpritePack::default()
                .add_ordinal_file_scaled("TMAPS0-0", &bytes[..bytes.len() - 1], 128)
                .is_err()
        );
        assert!(
            HdSpritePack::default()
                .add_ordinal_file_scaled("TMAPS0-0", &bytes, 256)
                .is_err()
        );
        bytes.push(0);
        assert!(
            HdSpritePack::default()
                .add_ordinal_file_scaled("TMAPS0-0", &bytes, 128)
                .is_err()
        );
    }
}
