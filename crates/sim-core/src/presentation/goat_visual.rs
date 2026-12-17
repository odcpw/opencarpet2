//! Presentation-only replacement of the MC2 Goat's directional source frames.
//!
//! The source animation clocks, projection, draw admission and gameplay hash
//! remain authoritative. This carrier only supplies alternative indexed pixels.
use super::source_indexed_visual::SourceIndexedVisual;
use sim_definition::BoundPresentationAsset;

pub(crate) const GOAT_VISUAL_SLOT: &str = "presentation.creature.goat.animated_sprite";
const DIRECTIONS: usize = 3;
const STATES: usize = 5;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct GoatVisual(SourceIndexedVisual);

impl GoatVisual {
    pub(crate) fn from_bound(
        asset: &BoundPresentationAsset,
        owner_palette: &[u8],
    ) -> Result<Self, String> {
        if asset.slot_id != GOAT_VISUAL_SLOT {
            return Err("Goat visual uses the campaign Goat sprite slot".into());
        }
        Self::from_class_bound(asset, owner_palette)
    }

    pub(crate) fn from_class_bound(
        asset: &BoundPresentationAsset,
        owner_palette: &[u8],
    ) -> Result<Self, String> {
        if asset.asset.frame_count as usize != DIRECTIONS * STATES {
            return Err(
                "Goat visual requires three directions with five source states each".into(),
            );
        }
        SourceIndexedVisual::from_bound(asset, owner_palette).map(Self)
    }

    pub(crate) fn content_address(&self) -> &str {
        &self.0.content_address
    }

    /// Source compatibility translates selectors and clock state at this boundary.
    /// The returned frame has the current source sprite's extent.
    pub(crate) fn source_frame(
        &self,
        selector: u16,
        state: usize,
        width: usize,
        height: usize,
    ) -> Option<Vec<u8>> {
        let direction = usize::from(selector.checked_sub(152)?);
        if direction >= DIRECTIONS || state >= STATES {
            return None;
        }
        self.0
            .resized_frame(direction * STATES + state, width, height)
    }
}
