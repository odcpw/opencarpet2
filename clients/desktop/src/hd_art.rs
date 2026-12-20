//! Local presentation-only replacements; stock dimensions remain authoritative.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Deserialize)]
struct VisualPack {
    schema: String,
    #[serde(default)] banks: VisualBanks,
}
#[derive(Default, Deserialize)]
struct VisualBanks {
    #[serde(default)] hud: HashMap<String, VisualBank>,
}
#[derive(Deserialize)]
struct VisualBank { indexed: Option<VisualIndexed> }
#[derive(Deserialize)]
struct VisualIndexed { path: String, sha256: String, tile_size: u16 }

fn read_v2_hud(root: &Path, bank: &str) -> Option<Vec<u8>> {
    let pack: VisualPack = serde_json::from_slice(&fs::read(root.join("pack.json")).ok()?).ok()?;
    if pack.schema != "carpet-visual-pack/v2" { return None; }
    let layer = pack.banks.hud.get(bank)?.indexed.as_ref()?;
    // HUD's current compositor accepts exactly two-times records.
    if layer.tile_size != 64 || !Path::new(&layer.path).components().all(|part| matches!(part, Component::Normal(_))) { return None; }
    let base = root.canonicalize().ok()?;
    let file = root.join(&layer.path).canonicalize().ok()?;
    if !file.starts_with(base) { return None; }
    let bytes = fs::read(file).ok()?;
    (format!("{:x}", Sha256::digest(&bytes)) == layer.sha256).then_some(bytes)
}

#[derive(Deserialize)]
struct Manifest {
    schema: String,
    menu: HashMap<String, MenuEntry>,
    #[serde(default)]
    menu_indexed: HashMap<String, IndexedEntry>,
    #[serde(default)]
    hud: HashMap<String, BankReceipt>,
}

#[derive(Deserialize)]
struct BankReceipt {
    path: String,
    output_sha256: String,
}

#[derive(Deserialize)]
struct IndexedEntry {
    width: usize,
    height: usize,
    path: String,
    source_sha256: String,
    output_sha256: String,
    mask_path: Option<String>,
    mask_source_sha256: Option<String>,
    mask_output_sha256: Option<String>,
}

#[derive(Deserialize)]
struct MenuEntry {
    width: usize,
    height: usize,
    path: String,
    source_sha256: String,
    output_sha256: String,
}

pub(crate) struct MenuArt {
    root: PathBuf,
    entries: HashMap<String, MenuEntry>,
    indexed: HashMap<String, IndexedEntry>,
}

pub(crate) struct HudArt {
    frames: HashMap<u16, Vec<HudFrame>>,
}

struct HudFrame {
    width: usize,
    height: usize,
    indices: Vec<u8>,
    mask: Vec<u8>,
    hd_indices: Vec<u8>,
    hd_mask: Vec<u8>,
}

impl HudArt {
    pub(crate) fn from_env(bank: &str) -> Option<Self> {
        if bank.is_empty() || !bank.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return None;
        }
        let root = crate::cli::hd_art_root()?;
        if root.join("pack.json").is_file() {
            return Self::parse(&read_v2_hud(&root, bank)?);
        }
        let manifest: Manifest = serde_json::from_slice(&fs::read(root.join("manifest.json")).ok()?).ok()?;
        if manifest.schema != "mc2-owner-scale2x/v1" { return None; }
        let receipt = manifest.hud.get(bank)?;
        let expected = format!("hud/{bank}.scale2x.bin");
        if receipt.path != expected { return None; }
        let bytes = fs::read(root.join(expected)).ok()?;
        if format!("{:x}", Sha256::digest(&bytes)) != receipt.output_sha256 { return None; }
        Self::parse(&bytes)
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.get(..8)? != b"MC2HDH1\0" {
            return None;
        }
        let count = u32::from_le_bytes(bytes.get(8..12)?.try_into().ok()?);
        let mut frames: HashMap<u16, Vec<HudFrame>> = HashMap::new();
        let mut pos = 12usize;
        for _ in 0..count {
            let header = bytes.get(pos..pos.checked_add(6)?)?;
            let selector = u16::from_le_bytes([header[0], header[1]]);
            let width = usize::from(u16::from_le_bytes([header[2], header[3]]));
            let height = usize::from(u16::from_le_bytes([header[4], header[5]]));
            let n = width.checked_mul(height).filter(|n| *n > 0)?;
            pos += 6;
            let end = pos.checked_add(n.checked_mul(10)?)?;
            let pixels = bytes.get(pos..end)?;
            let frame = HudFrame {
                width,
                height,
                indices: pixels[..n].to_vec(),
                mask: pixels[n..2 * n].to_vec(),
                hd_indices: pixels[2 * n..6 * n].to_vec(),
                hd_mask: pixels[6 * n..10 * n].to_vec(),
            };
            frames.entry(selector).or_default().push(frame);
            pos = end;
        }
        (pos == bytes.len()).then_some(Self { frames })
    }

    pub(crate) fn pixels(
        &self,
        selector: u16,
        width: usize,
        height: usize,
        indices: &[u8],
        mask: &[u8],
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let frame = self.frames.get(&selector)?.iter().find(|frame| {
            frame.width == width
                && frame.height == height
                && frame.indices == indices
                && frame.mask == mask
        })?;
        Some((frame.hd_indices.clone(), frame.hd_mask.clone()))
    }

    pub(crate) fn glyph_mask(
        &self,
        selector: usize,
        width: usize,
        height: usize,
        mask: &[u8],
    ) -> Option<Vec<u8>> {
        let selector = u16::try_from(selector).ok()?;
        let frame =
            self.frames.get(&selector)?.iter().find(|frame| {
                frame.width == width && frame.height == height && frame.mask == mask
            })?;
        Some(frame.hd_mask.clone())
    }
}

impl MenuArt {
    pub(crate) fn from_env() -> Option<Self> {
        let root = crate::cli::hd_art_root()?;
        let manifest = fs::read(root.join("manifest.json")).ok()?;
        let parsed: Manifest = serde_json::from_slice(&manifest).ok()?;
        if parsed.schema != "mc2-owner-scale2x/v1" { return None; }
        Some(Self {
            root,
            entries: parsed.menu,
            indexed: parsed.menu_indexed,
        })
    }

    fn sidecar(&self, path: &str, hash: &str, length: usize) -> Option<Vec<u8>> {
        let rel = Path::new(path);
        if !rel
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            || !rel.starts_with("menu")
        {
            return None;
        }
        let data = fs::read(self.root.join(rel)).ok()?;
        (data.len() == length && format!("{:x}", Sha256::digest(&data)) == hash).then_some(data)
    }

    pub(crate) fn indexed(
        &self,
        path: &str,
        width: usize,
        height: usize,
        source: &[u8],
        mask: Option<&[u8]>,
    ) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
        let entry = self.indexed.get(path)?;
        let n = width.checked_mul(height)?;
        if (entry.width, entry.height) != (width, height)
            || source.len() != n
            || format!("{:x}", Sha256::digest(source)) != entry.source_sha256
        {
            return None;
        }
        let enhanced = self.sidecar(&entry.path, &entry.output_sha256, n.checked_mul(4)?)?;
        let enhanced_mask = match mask {
            Some(mask) => {
                if mask.len() != n
                    || format!("{:x}", Sha256::digest(mask))
                        != *entry.mask_source_sha256.as_ref()?
                {
                    return None;
                }
                Some(self.sidecar(
                    entry.mask_path.as_ref()?,
                    entry.mask_output_sha256.as_ref()?,
                    n.checked_mul(4)?,
                )?)
            }
            None => None,
        };
        Some((enhanced, enhanced_mask))
    }

    /// Preserve logical extent, with premultiplied alpha when reducing the
    /// packed 2x image so transparent edge colors do not create halos.
    pub(crate) fn apply(
        &self,
        path: &str,
        width: usize,
        height: usize,
        original: Vec<u8>,
    ) -> Vec<u8> {
        let Some(entry) = self.entries.get(path) else {
            return original;
        };
        if (entry.width, entry.height) != (width, height)
            || width.checked_mul(height).and_then(|n| n.checked_mul(4)) != Some(original.len())
            || format!("{:x}", Sha256::digest(&original)) != entry.source_sha256
        {
            return original;
        }
        let rel = Path::new(&entry.path);
        if !rel
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            || !rel.starts_with("menu")
        {
            return original;
        }
        let Ok(hd) = fs::read(self.root.join(rel)) else {
            return original;
        };
        if original.len().checked_mul(4) != Some(hd.len())
            || format!("{:x}", Sha256::digest(&hd)) != entry.output_sha256
        {
            return original;
        }
        reduce_rgba_2x(&hd, width, height)
    }
}

fn reduce_rgba_2x(hd: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut result = vec![0; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let mut alpha = 0u32;
            let mut rgb = [0u32; 3];
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = ((y * 2 + dy) * width * 2 + x * 2 + dx) * 4;
                    let a = u32::from(hd[i + 3]);
                    alpha += a;
                    for channel in 0..3 {
                        rgb[channel] += u32::from(hd[i + channel]) * a;
                    }
                }
            }
            let out = (y * width + x) * 4;
            if alpha != 0 {
                for channel in 0..3 {
                    result[out + channel] = (rgb[channel] / alpha) as u8;
                }
            }
            result[out + 3] = ((alpha + 2) / 4) as u8;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsample_keeps_logical_size_and_uses_premultiplied_alpha() {
        let pixels = [255, 0, 0, 255, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, 0];
        assert_eq!(reduce_rgba_2x(&pixels, 1, 1), [255, 0, 0, 128]);
    }

    #[test]
    fn hud_records_require_matching_indices_and_masks() {
        let mut bytes = b"MC2HDH1\0\x01\0\0\0".to_vec();
        bytes.extend_from_slice(&[5, 0, 1, 0, 1, 0, 7, 1]);
        bytes.extend_from_slice(&[7, 8, 8, 7, 1, 1, 1, 1]);
        let pack = HudArt::parse(&bytes).unwrap();
        assert_eq!(
            pack.pixels(5, 1, 1, &[7], &[1]),
            Some((vec![7, 8, 8, 7], vec![1; 4]))
        );
        assert!(pack.pixels(5, 1, 1, &[7], &[0]).is_none());
        assert!(pack.pixels(5, 1, 1, &[8], &[1]).is_none());
        assert!(HudArt::parse(&bytes[..bytes.len() - 1]).is_none());
    }
}
