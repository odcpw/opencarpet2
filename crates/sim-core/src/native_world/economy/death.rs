//! Death bursts and player death-marker ownership.

use crate::native_world::*;

impl WorldObjectState {
    #[must_use]
    pub fn source_owner(&self, source_entity_index: u16) -> u16 {
        self.source_owner
            .get(&source_entity_index)
            .copied()
            .unwrap_or_default()
    }

    /// Source `KillEntity_1C930` allocates a class-10/model-1/action-1
    /// death-burst row immediately after `TransformEntityToManaSphere` unless
    /// the dying entity's suppression bit is set.  The Level 2 Goat seam
    /// supplies the same ordered allocation through this production economy
    /// method; the burst's one-tick lifetime is consumed by its own dynamic
    /// source handler below.
    pub fn spawn_death_burst_from_death(
        &mut self,
        parent_entity_index: u16,
        position: Position,
    ) -> Option<u16> {
        let id_entity_index = self.source_owner(parent_entity_index);
        self.spawn_death_burst_from_death_with_id(parent_entity_index, id_entity_index, position)
    }

    /// Variant used by typed creature families that retain the source
    /// `id_0x1A` independently from their owner/player relation.
    pub fn spawn_death_burst_from_death_with_id(
        &mut self,
        parent_entity_index: u16,
        id_entity_index: u16,
        position: Position,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let burst = DeathBurstRow {
            source_entity_index,
            entity_rng,
            parent_entity_index,
            id_entity_index,
            position,
            max_life: PLAYER_DEATH_BURST_MAX_LIFE,
            life_ticks: 1,
            subspell_index: PLAYER_DEATH_BURST_SUBSPELL_INDEX,
            // NewAdd0A01 clears damageability, sets replacement eligibility,
            // and AddEventToMap publishes map membership before dispatch.
            control_flags: SOURCE_REPLACEABLE_FLAG | 4,
            source_byte_3e: source_entity_index as u8,
            active: true,
        };
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("Level 2 death-burst source slot fits the map chain");
        self.death_bursts.push(burst);
        self.events.push(EconomyEvent::DeathBurstSpawned {
            source_entity_index,
            parent_entity_index,
            id_entity_index,
        });
        debug_assert_eq!(
            (DEATH_BURST_CLASS, DEATH_BURST_MODEL, DEATH_BURST_ACTION),
            (10, 1, 1)
        );
        Some(source_entity_index)
    }

    /// Ground an ordinary action-42 visit. The possession adapter below
    /// additionally resolves and consumes its current claimant mailbox.
    pub fn step_player_death_marker_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(marker) = self
            .player_death_markers
            .iter_mut()
            .find(|marker| marker.active && marker.source_entity_index == source_slot)
        else {
            return false;
        };
        marker.position.z = terrain.ground_height(marker.position);
        marker.dispatch_phase = marker.dispatch_phase.wrapping_add(1);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: marker.position.x,
                y: marker.position.y,
            })
            .is_ok()
    }

    /// Source 36AE0 grounds first, then consumes word68. The caller resolves
    /// the possessor's current class and applies the returned physical word94
    /// transfer over the complete source arena before publishing this marker.
    pub(crate) fn step_player_death_marker_possession(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        possessor_class: Option<u8>,
    ) -> Option<u16> {
        if !self.step_player_death_marker_slot(source_slot, terrain) {
            return None;
        }
        let marker = self
            .player_death_markers
            .iter_mut()
            .find(|marker| marker.source_entity_index == source_slot)?;
        let possessor = marker.pending_possession_owner;
        if possessor == 0 {
            return None;
        }
        let transfer =
            (possessor_class == Some(3) && marker.player_entity_index == 0).then_some(possessor);
        marker.pending_possession_owner = 0;
        marker.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        transfer
    }

    /// Advance the source class-10/model-1/action-1 burst.  ApplyEvents'
    /// model-1 fallthrough unconditionally disables the row after its action
    /// callback, so one live handler visit is the complete source lifetime.
    pub fn step_death_burst_slot(&mut self, source_slot: u16) -> bool {
        let Some(burst) = self
            .death_bursts
            .iter_mut()
            .find(|burst| burst.active && burst.source_entity_index == source_slot)
        else {
            return false;
        };
        burst.life_ticks = burst.life_ticks.wrapping_sub(1);
        burst.source_byte_3e = burst.source_byte_3e.wrapping_add(1);
        burst.active = false;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: false,
                x: burst.position.x,
                y: burst.position.y,
            })
            .expect("Level 2 death-burst source slot fits the map chain");
        self.events.push(EconomyEvent::DeathBurstExpired {
            source_entity_index: source_slot,
            parent_entity_index: burst.parent_entity_index,
        });
        true
    }

    /// Return model-1 rows disabled by the preceding source pass. The slot is
    /// not reusable during the callback that hid it; the next pass boundary
    /// performs the source `sub_57F20` unlink/release.
    pub(crate) fn reclaim_death_burst_rows_at_source_boundary(&mut self) {
        let reclaimed = self
            .death_bursts
            .iter()
            .filter(|burst| !burst.active || burst.control_flags & ENTITY_DRAW_DISABLED_BIT != 0)
            .map(|burst| (burst.source_entity_index, burst.entity_rng))
            .collect::<Vec<_>>();
        self.death_bursts
            .retain(|burst| burst.active && burst.control_flags & ENTITY_DRAW_DISABLED_BIT == 0);
        for (slot, entity_rng) in reclaimed {
            self.release_slot(slot, Some(entity_rng));
        }
    }
}
