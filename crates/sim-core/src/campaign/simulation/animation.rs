use crate::native_world::{Mc2Simulation, NativeWorldError, Result};
use std::sync::Arc;

impl Mc2Simulation {
    pub(crate) fn apply_primary_sprite_visibility(
        &mut self,
        tick: u64,
        handles: &[crate::campaign::source_arena::SourceEntityHandle],
    ) -> std::result::Result<Vec<(u16, u32)>, String> {
        if tick != self.state.tick {
            return Err("primary sprite feedback tick no longer matches authority".into());
        }
        let arena = &mut self.session.state.live.arena;
        for &handle in handles {
            match arena.resolve(handle) {
                Some(crate::campaign::source_arena::SourceEntityView::Imported(row))
                    if row.control_flags & 0x4000_0000 != 0 => {}
                _ => {
                    return Err(format!(
                        "primary sprite feedback lost current source identity {handle:?}"
                    ));
                }
            }
        }
        let mut changed = Vec::new();
        for &handle in handles {
            let row = &mut arena.entities[usize::from(handle.source_slot)];
            if row.subspell_index & 0x40 == 0 {
                row.set_subspell_index(row.subspell_index | 0x40);
                changed.push((handle.source_slot, handle.generation));
            }
        }
        Ok(changed)
    }

    pub(crate) fn bind_source_animation_catalog(
        &mut self,
        catalog: crate::source_animation::SourceTmapCatalog,
        payloads: Arc<[Box<[u8]>]>,
        owner: Arc<str>,
    ) -> Result<()> {
        let mut authored = self
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .filter(|row| row.index > 0 && row.index < 1200)
            .collect::<Vec<_>>();
        authored.sort_unstable_by_key(|row| row.index);
        let authored = authored
            .iter()
            .map(|row| (row.kind, row.subtype))
            .collect::<Vec<_>>();
        let animations = crate::source_animation::SourceAnimationResidency::initialize(
            catalog,
            &self.session.definition.presentation,
            &authored,
        )
        .map_err(NativeWorldError::new)?;
        self.session.state.live.source_animations = animations;
        self.session.state.live.source_animation_payloads = payloads;
        self.session.state.live.source_animation_owner = Some(owner);
        self.session.state.live.source_animation_clocks = Default::default();
        self.session.rebase();
        Ok(())
    }

    /// Current source-owned SS2 pixels. An absent selector uses its immutable
    /// owner base image; no read changes residency, demand, or playback.
    pub fn source_tmap_images(&self) -> Vec<(u16, Vec<u8>)> {
        let clocks = &self.session.state.live.source_animation_clocks;
        (0..crate::source_animation::SOURCE_TMAP_COUNT)
            .filter_map(|selector| {
                clocks
                    .pixels(selector as u16)
                    .map(|pixels| (selector as u16, pixels.to_vec()))
            })
            .collect()
    }

    pub(crate) fn source_tmap_is_animated(&self, selector: u16) -> bool {
        self.session
            .state
            .live
            .source_animations
            .catalog()
            .and_then(|catalog| catalog.record(selector))
            .is_some_and(|row| {
                row.encoded_frame_count.is_some() || matches!(row.group, 311 | 480 | 488 | 496)
            })
    }

    /// Both receipt consumers validate before either authoritative owner is
    /// mutated. A failed demand or stale handle leaves the whole frame unapplied.
    pub(crate) fn apply_source_render_feedback(
        &mut self,
        tick: u64,
        handles: &[crate::campaign::source_arena::SourceEntityHandle],
        demands: &[u16],
    ) -> std::result::Result<(Vec<(u16, u32)>, Vec<u16>), String> {
        let live = &self.session.state.live;
        let mut animations = live.source_animations.clone();
        let mut clocks = live.source_animation_clocks.clone();
        let mut changed_demands = Vec::new();
        for &selector in demands {
            let allocated = animations.demand(selector)?;
            let marked = match live.source_animation_payloads.get(usize::from(selector)) {
                Some(payload) => clocks.latch_draw_demand(selector, payload, &animations)?,
                None if live.source_animation_payloads.is_empty() => false,
                None => return Err(format!("source TMAP{selector} payload unavailable")),
            };
            if allocated || marked {
                changed_demands.push(selector);
            }
        }
        clocks.discard_unresident(&animations);
        let changed = self.apply_primary_sprite_visibility(tick, handles)?;
        self.session.state.live.source_animations = animations;
        self.session.state.live.source_animation_clocks = clocks;
        Ok((changed, changed_demands))
    }

    pub(crate) fn validate_source_animation_catalog(
        &self,
        catalog: Option<&crate::source_animation::SourceTmapCatalog>,
    ) -> std::result::Result<(), String> {
        let animations = &self.session.state.live.source_animations;
        if match catalog {
            Some(catalog) => animations.matches_catalog(catalog),
            None => !animations.is_bound(),
        } {
            Ok(())
        } else {
            Err("render demand belongs to a different source TMAP catalog".into())
        }
    }

    pub(crate) fn validate_source_animation_owner(
        &self,
        cache: &str,
    ) -> std::result::Result<(), String> {
        if self
            .source_animation_owner
            .as_deref()
            .is_some_and(|owner| owner != cache)
        {
            return Err("source animation pixels belong to a different owner material bank".into());
        }
        Ok(())
    }
}
