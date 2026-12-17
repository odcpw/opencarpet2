//! Map authored frame pixels into the environment palette at presentation bind.

use sim_definition::BoundPresentationAsset;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceIndexedVisual {
    pub(crate) content_address: String,
    width: usize,
    height: usize,
    frames: Vec<Vec<u8>>,
}

impl SourceIndexedVisual {
    pub(crate) fn from_bound(
        asset: &BoundPresentationAsset,
        owner_palette: &[u8],
    ) -> Result<Self, String> {
        let image = &asset.asset;
        if owner_palette.len() != 768
            || image.width == 0
            || image.height == 0
            || image.frame_count == 0
            || image.palette_rgba8.is_empty()
            || image.palette_rgba8.len() % 4 != 0
        {
            return Err("indexed replacement or environment palette is malformed".into());
        }
        let width = usize::from(image.width);
        let height = usize::from(image.height);
        let extent = width * height;
        if extent.checked_mul(usize::from(image.frame_count)) != Some(image.indices.len()) {
            return Err("indexed replacement frame extent differs".into());
        }

        let mut remap = Vec::with_capacity(image.palette_rgba8.len() / 4);
        for color in image.palette_rgba8.chunks_exact(4) {
            match color[3] {
                0 => remap.push(0),
                255 => {
                    // Index zero is reserved for transparency by the source rasterizer.
                    let nearest = (1..256)
                        .min_by_key(|&index| {
                            color[..3]
                                .iter()
                                .zip(&owner_palette[index * 3..][..3])
                                .map(|(&value, &owner)| {
                                    let difference = i32::from(value) - i32::from(owner);
                                    difference * difference
                                })
                                .sum::<i32>()
                        })
                        .expect("environment palette has visible indices");
                    remap.push(nearest as u8);
                }
                _ => return Err("indexed replacement requires binary transparency".into()),
            }
        }

        let frames = image
            .indices
            .chunks_exact(extent)
            .map(|frame| {
                frame
                    .iter()
                    .map(|&index| {
                        remap.get(usize::from(index)).copied().ok_or_else(|| {
                            "indexed replacement palette index is out of range".to_owned()
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            content_address: asset.content_address.clone(),
            width,
            height,
            frames,
        })
    }

    pub(crate) fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub(crate) fn resized_frame(
        &self,
        index: usize,
        width: usize,
        height: usize,
    ) -> Option<Vec<u8>> {
        let frame = self.frames.get(index)?;
        if width == 0 || height == 0 {
            return None;
        }
        let mut pixels = Vec::with_capacity(width.checked_mul(height)?);
        for y in 0..height {
            let row = y * self.height / height * self.width;
            for x in 0..width {
                pixels.push(frame[row + x * self.width / width]);
            }
        }
        Some(pixels)
    }
}
