//! Opening mission dynamic-light ordering and presentation.

use super::{ENTITY_POOL_SIZE, LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE, Level1MissionState};
use crate::FlightState;
use crate::campaign::source_record::SOURCE_DISABLED_FLAG;
use crate::campaign::source_record::SourceEntityView;
use crate::dynamic_lighting::{
    DYNAMIC_LIGHT_CAPACITY, DynamicLightLinkedEntity, DynamicLightSlot,
    DynamicLightingExecutionReceipt,
};

impl Level1MissionState {
    #[must_use]
    pub const fn dynamic_lights(&self) -> &[DynamicLightSlot; DYNAMIC_LIGHT_CAPACITY] {
        self.dynamic_lighting.slots()
    }

    #[must_use]
    pub const fn dynamic_light_active_count(&self) -> u8 {
        self.dynamic_lighting.active_count()
    }

    #[must_use]
    pub fn dynamic_lighting_hash_v1(&self) -> u64 {
        self.dynamic_lighting.hash_v1()
    }

    pub fn dynamic_lighting_execution_receipt(
        &self,
        shading: &[u8],
    ) -> Result<DynamicLightingExecutionReceipt, String> {
        self.dynamic_lighting.execution_receipt(shading)
    }

    /// Source `sub_848A0`, scheduled once after PlayerEvents and before the
    /// first UpdateEntities pass.
    pub fn subtract_dynamic_lighting_before_updates(&self, shading: &mut [u8]) {
        self.dynamic_lighting
            .subtract_previous(shading, LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE);
    }

    /// Source `sub_84B80`, scheduled once after the final UpdateEntities pass
    /// and before objective evaluation.
    pub fn service_dynamic_lighting_after_updates(
        &mut self,
        player: &FlightState,
        imported_live: &[SourceEntityView],
        ground_heights: &[u8],
        shading: &mut [u8],
    ) {
        let mut linked = [None; ENTITY_POOL_SIZE];
        for fallback in self.source_entity_views(player, imported_live) {
            let Some(view) = self.current_source_entity_view(
                player,
                fallback.source_entity_index,
                Some(fallback),
            ) else {
                continue;
            };
            linked[usize::from(view.source_entity_index)] = Some(DynamicLightLinkedEntity {
                position: view.position,
                life: view.life,
                disabled: !view.active || view.control_flags & SOURCE_DISABLED_FLAG != 0,
            });
        }
        self.dynamic_lighting.service_recompute(
            shading,
            LEVEL1_LIGHTING_IS_NIGHT_OR_CAVE,
            |source_entity_index| linked[usize::from(source_entity_index)],
            |x, y| {
                crate::mc2_terrain::interpolate_ground(ground_heights, x, y)
                    .try_into()
                    .expect("u8 terrain interpolation fits i16")
            },
        );
    }
}
