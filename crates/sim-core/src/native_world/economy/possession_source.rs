//! Possession allocation and current-address source-arena integration.

use super::possession::PossessionStep;
#[cfg(test)]
use super::test_support::observe_possession_impact;
use crate::native_world::*;

impl crate::campaign::source_arena::SourceArena {
    /// Resolve the actual fixed-address actor mailbox alongside the typed
    /// house and mana owners visited by the same Possession pulse.
    pub(crate) fn step_possession_effect_source(
        &mut self,
        source_slot: u16,
        houses: &mut HouseFamily,
    ) -> bool {
        self.objects.step_possession_effect_slot_with_entities(
            source_slot,
            houses,
            Some(&mut self.entities),
        )
    }

    /// Terminal NewEvent competes with raw and typed arena occupants through
    /// the same allocator as the ordinary source constructors.
    pub(crate) fn step_possession_projectile_source(
        &mut self,
        terrain: &mut SessionTerrain,
        houses: &[HouseState],
        house_slots: &[u16],
        slot: u16,
    ) -> PossessionStep {
        self.step_possession_projectile_source_inner(terrain, houses, house_slots, slot, None)
    }

    pub(crate) fn step_possession_projectile_source_with_frame(
        &mut self,
        terrain: &mut SessionTerrain,
        houses: &[HouseState],
        house_slots: &[u16],
        slot: u16,
        frame: &crate::native_world::source_target::PossessionCollisionFrame,
    ) -> PossessionStep {
        self.step_possession_projectile_source_inner(
            terrain,
            houses,
            house_slots,
            slot,
            Some(frame),
        )
    }

    fn step_possession_projectile_source_inner(
        &mut self,
        terrain: &mut SessionTerrain,
        houses: &[HouseState],
        house_slots: &[u16],
        slot: u16,
        frame: Option<&crate::native_world::source_target::PossessionCollisionFrame>,
    ) -> PossessionStep {
        // Observe the original generations before NewEvent can replace any
        // address. This receipt has no gameplay or persistent-state carrier.
        #[cfg(test)]
        let observed_origin = self
            .objects
            .possession_projectiles
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
            .and_then(|row| {
                Some((
                    self.handle(slot)?,
                    self.handle(row.holder_entity_index)?,
                    self.handle(row.source_id_entity_index)?,
                ))
            });
        let mut step = self.objects.advance_possession_projectile_slot(
            slot,
            terrain,
            houses,
            house_slots,
            &self.entities,
            frame,
        );
        if let Some(target) = step.pending_tiered_contact {
            let projectile = self
                .objects
                .possession_projectiles
                .iter()
                .find(|row| row.source_entity_index == slot)
                .copied()
                .expect("contacting Possession flyer remains until next source boundary");
            let target_id = |slot: u16| {
                self.entities
                    .get(usize::from(slot))
                    .filter(|row| slot != 0 && row.active)
                    .map(|row| row.source_id)
                    .or_else(|| {
                        self.objects
                            .spheres
                            .iter()
                            .find(|row| row.active && row.source_entity_index == slot)
                            .map(|row| row.source_entity_index)
                    })
                    .or_else(|| {
                        houses
                            .iter()
                            .find(|row| row.entity_index == slot)
                            .map(|row| row.source_id)
                    })
            };
            let hit = frame
                .map_or_else(
                    || target_id(target).zip(target_id(projectile.target_source_entity_index)),
                    |frame| {
                        frame
                            .targets
                            .iter()
                            .find(|row| row.slot == target)
                            .map(|row| row.source_id)
                            .zip(frame.guidance_source_id)
                    },
                )
                .is_some_and(|(hit, prior)| hit == prior);
            if let Some(child) = self.allocate_source_slot_with_terrain(terrain) {
                let model = if projectile.output_model == 69 {
                    70
                } else {
                    12
                };
                if self
                    .objects
                    .initialize_possession_effect_model(child, projectile, model)
                    .is_some()
                {
                    #[cfg(test)]
                    observe_possession_impact(self, child, observed_origin);
                    crate::world::effects::sync_position(
                        self,
                        terrain,
                        child,
                        projectile.position,
                        true,
                        false,
                    )
                    .expect("allocated Possession contact effect has a valid fixed map slot");
                    step.accuracy = Some((projectile.source_id_entity_index, hit));
                }
            }
            if matches!(projectile.output_model, 0 | 54 | 69)
                && let Some(child) = self.allocate_source_slot_with_terrain(terrain)
            {
                let born = if projectile.output_model == 0 {
                    let result = self.objects.initialize_class10_model0_effect(
                        child,
                        0,
                        projectile.source_id_entity_index,
                        projectile.yaw,
                        projectile.pitch,
                        projectile.position,
                        400,
                        0,
                        0x0002_0000,
                        128,
                        128,
                    );
                    if let Some(row) = self
                        .objects
                        .model17_spawned_children
                        .iter_mut()
                        .find(|row| row.source_entity_index == child)
                    {
                        row.dword_0x10 = projectile.source_dword_10;
                    }
                    if result.is_some() {
                        crate::world::effects::sync_position(
                            self,
                            terrain,
                            child,
                            projectile.position,
                            true,
                            false,
                        )
                        .expect("allocated Possession model0 effect has a valid fixed map slot");
                    }
                    result.is_some()
                } else {
                    self.objects
                        .initialize_possession_attraction(child, projectile);
                    true
                };
                if born {
                    step.secondary_accuracy = Some((projectile.source_id_entity_index, hit));
                    step.direct_hit_owner = Some(projectile.source_id_entity_index);
                }
            }
            step.pending_tiered_contact = None;
            return step;
        }
        if !step.pending_basic {
            return step;
        }
        let Some(projectile) = self
            .objects
            .possession_projectiles
            .iter()
            .find(|row| row.source_entity_index == slot)
            .copied()
        else {
            return step;
        };
        let Some(child) = self.allocate_source_slot_with_terrain(terrain) else {
            return step;
        };
        {
            if self
                .objects
                .initialize_possession_effect(child, projectile)
                .is_none()
            {
                return step;
            }
            #[cfg(test)]
            observe_possession_impact(self, child, observed_origin);
            let id = |slot: u16| {
                self.entities
                    .get(usize::from(slot))
                    .filter(|row| slot != 0 && row.active)
                    .map(|row| row.source_id)
                    .or_else(|| {
                        self.objects
                            .spheres
                            .iter()
                            .find(|row| slot != 0 && row.active && row.source_entity_index == slot)
                            .map(|row| row.source_entity_index)
                    })
            };
            let hit = frame
                .map_or_else(
                    || {
                        step.pending_contact
                            .and_then(id)
                            .zip(id(projectile.target_source_entity_index))
                    },
                    |frame| {
                        step.pending_contact
                            .and_then(|slot| frame.targets.iter().find(|row| row.slot == slot))
                            .map(|row| row.source_id)
                            .zip(frame.guidance_source_id)
                    },
                )
                .is_some_and(|(hit, prior)| hit == prior);
            step.accuracy = Some((projectile.source_id_entity_index, hit));
            if step.pending_contact.is_some() {
                step.direct_hit_owner = Some(projectile.source_id_entity_index);
            }
        }
        if let Some(flyer) = self
            .objects
            .possession_projectiles
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
        {
            flyer.active = false;
        }
        crate::world::effects::sync_position(
            self,
            terrain,
            child,
            projectile.position,
            true,
            false,
        )
        .expect("allocated Possession terminal effect has a valid fixed map slot");
        step.live = false;
        step.pending_basic = false;
        step
    }
}
