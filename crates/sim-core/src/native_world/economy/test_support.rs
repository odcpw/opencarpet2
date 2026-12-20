//! Observations and isolated arena fixtures for economy tests.

use super::castle_defenders::{CastleCollectorConsumer, CastleCollectorTarget};
use super::fireball::{FireballBirth, FireballStep};
use super::possession::PossessionStep;
use crate::native_world::*;

#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct CastleBurialReceipt {
    pub(crate) child: crate::campaign::source_arena::SourceEntityHandle,
    pub(crate) watched: crate::campaign::source_arena::SourceEntityHandle,
    pub(crate) stage: u8,
    pub(crate) cell: (u8, u8),
    pub(crate) owner: u16,
    pub(crate) flags_before: u32,
    pub(crate) flags_after: u32,
}

#[cfg(test)]
thread_local! {
    pub(super) static CASTLE_BURIAL_TRACE: std::cell::RefCell<Option<(
        crate::campaign::source_arena::SourceEntityHandle, Vec<CastleBurialReceipt>,
    )>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn watch_castle_burial(target: crate::campaign::source_arena::SourceEntityHandle) {
    CASTLE_BURIAL_TRACE.with(|trace| *trace.borrow_mut() = Some((target, Vec::new())));
}

#[cfg(test)]
pub(crate) fn take_castle_burial() -> Vec<CastleBurialReceipt> {
    CASTLE_BURIAL_TRACE.with(|trace| {
        trace
            .borrow_mut()
            .take()
            .map_or_else(Vec::new, |(_, rows)| rows)
    })
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CastleDamageReceipt {
    pub(crate) target: crate::campaign::source_arena::SourceEntityHandle,
    pub(crate) mailbox_before: (i32, u16),
    pub(crate) mailbox_after: (i32, u16),
    pub(crate) life_before: i32,
    pub(crate) life_after: i32,
    pub(crate) event_cursor: usize,
}

#[cfg(test)]
thread_local! {
    pub(super) static CASTLE_DAMAGE_TRACE: std::cell::RefCell<Option<(
        crate::campaign::source_arena::SourceEntityHandle, Vec<CastleDamageReceipt>,
    )>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn start_castle_damage_trace(target: crate::campaign::source_arena::SourceEntityHandle) {
    CASTLE_DAMAGE_TRACE.with(|trace| *trace.borrow_mut() = Some((target, Vec::new())));
}

/// End the explicitly selected generation scope and return its observations.
#[cfg(test)]
pub(crate) fn take_castle_damage_trace() -> Vec<CastleDamageReceipt> {
    CASTLE_DAMAGE_TRACE.with(|trace| {
        trace
            .borrow_mut()
            .take()
            .map_or_else(Vec::new, |(_, rows)| rows)
    })
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClaimedSphereLiftReceipt {
    pub(crate) sphere: crate::campaign::source_arena::SourceEntityHandle,
    pub(crate) holder: crate::campaign::source_arena::SourceEntityHandle,
    pub(crate) before: Position,
    pub(crate) holder_position: Position,
    pub(crate) lift_step: i16,
    pub(crate) proposal: Position,
    pub(crate) after: Position,
}

#[cfg(test)]
thread_local! {
    pub(super) static CLAIMED_SPHERE_LIFT_TRACE: std::cell::RefCell<Option<Vec<ClaimedSphereLiftReceipt>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn start_claimed_sphere_lift_trace() {
    CLAIMED_SPHERE_LIFT_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
pub(crate) fn take_claimed_sphere_lift_trace() -> Vec<ClaimedSphereLiftReceipt> {
    CLAIMED_SPHERE_LIFT_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PossessionSourceReceipt {
    ImpactBirth {
        effect: crate::campaign::source_arena::SourceEntityHandle,
        projectile: crate::campaign::source_arena::SourceEntityHandle,
        holder: crate::campaign::source_arena::SourceEntityHandle,
        owner: crate::campaign::source_arena::SourceEntityHandle,
        packet: PossessionEffect,
    },
    MailboxWrite {
        effect: crate::campaign::source_arena::SourceEntityHandle,
        target: crate::campaign::source_arena::SourceEntityHandle,
        source_id: u16,
        before_amount: u32,
        before_possessor: u16,
        amount: u32,
        possessor: u16,
    },
}

#[cfg(test)]
thread_local! {
    pub(super) static POSSESSION_TRACE: std::cell::RefCell<Option<Vec<PossessionSourceReceipt>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(crate) fn start_possession_trace() {
    POSSESSION_TRACE.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
pub(crate) fn take_possession_trace() -> Vec<PossessionSourceReceipt> {
    POSSESSION_TRACE.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
pub(super) fn observe_possession_impact(
    arena: &crate::campaign::source_arena::SourceArena,
    child: u16,
    origin: Option<(
        crate::campaign::source_arena::SourceEntityHandle,
        crate::campaign::source_arena::SourceEntityHandle,
        crate::campaign::source_arena::SourceEntityHandle,
    )>,
) {
    if let Some((projectile, holder, owner)) = origin
        && let Some(effect) = arena.handle(child)
        && let Some(packet) = arena
            .objects
            .possession_effects
            .iter()
            .find(|packet| packet.active && packet.source_entity_index == child)
            .copied()
    {
        POSSESSION_TRACE.with(|trace| {
            if let Some(trace) = trace.borrow_mut().as_mut() {
                trace.push(PossessionSourceReceipt::ImpactBirth {
                    effect,
                    projectile,
                    holder,
                    owner,
                    packet,
                });
            }
        });
    }
}

#[cfg(test)]
pub(super) struct EconomyCollectorTestConsumer;

#[cfg(test)]
impl CastleCollectorConsumer for EconomyCollectorTestConsumer {
    fn read(&self, economy: &WorldObjectState, slot: u16) -> Option<CastleCollectorTarget> {
        if let Some(row) = economy
            .spheres
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            return Some(CastleCollectorTarget {
                source_slot: slot,
                source_class: 10,
                source_model: 39,
                position: row.position,
                player_entity_index: row.player_entity_index,
                mana: row.mana,
                source_dword_10: 0,
                collision_yaw: row.collision_yaw,
                collision_pitch: row.collision_pitch,
                collision_roll: row.collision_roll,
                collision_fov: row.collision_fov,
            });
        }
        economy.castle_at(slot).map(|row| CastleCollectorTarget {
            source_slot: slot,
            source_class: 3,
            source_model: 2,
            position: row.position,
            player_entity_index: row.player_entity_index,
            mana: row.mana,
            source_dword_10: i32::from(row.level),
            collision_yaw: 0,
            collision_pitch: 0,
            collision_roll: 0,
            collision_fov: 0,
        })
    }
    fn set_attraction(
        &mut self,
        economy: &mut WorldObjectState,
        slot: u16,
        in_range: bool,
        holder: u16,
    ) {
        if let Some(row) = economy
            .spheres
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            if in_range {
                row.control_flags |= 0x40;
                row.assigned_defender_slot = holder;
            } else {
                row.control_flags &= !0x40;
            }
        }
    }
    fn add_mana(&mut self, economy: &mut WorldObjectState, slot: u16, delta: i32) {
        if let Some(row) = economy.castle_at_mut(slot) {
            row.mana = row.mana.wrapping_add(delta);
        }
    }
    fn hide(&mut self, economy: &mut WorldObjectState, slot: u16) {
        if let Some(row) = economy
            .spheres
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        {
            row.pending_delete = true;
            row.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        }
    }
    fn record_damage(&mut self) {}
}

impl WorldObjectState {
    /// Source `NewAdd0A0C_4E8C0` product for a successful possession flyer
    /// collision. This is intentionally private to the projectile callback:
    /// public production routes cannot create an ownership pulse directly.
    pub(crate) fn allocate_possession_effect(
        &mut self,
        projectile: PossessionProjectileRow,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_possession_effect(source_entity_index, projectile)
    }

    /// Source `CastPosses_65F60`: acquire/refresh model-1 guidance before the
    /// first move, strictly clamp the flyer before its source-ordered map scan,
    /// and retire only after model-12 allocation succeeds. A target contact
    /// shifts to that target's temporary source-top Z before allocation;
    /// allocation failure preserves that shifted flyer and its unchanged life
    /// for the next callback. On a miss, only a boundary still violated after
    /// the scan or signed lifetime expiry attempts model 12.
    pub(crate) fn step_possession_projectile_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        houses: &[HouseState],
        house_guidance_slots: &[u16],
        entities: &[EntitySnapshot],
    ) -> PossessionStep {
        let step = self.advance_possession_projectile_slot(
            source_slot,
            terrain,
            houses,
            house_guidance_slots,
            entities,
            None,
        );
        if !step.pending_basic {
            return step;
        }
        let projectile_index = self
            .possession_projectiles
            .iter()
            .position(|row| row.active && row.source_entity_index == source_slot)
            .expect("pending test Possession birth retains its flyer");
        let projectile = self.possession_projectiles[projectile_index];
        if self.allocate_possession_effect(projectile).is_some() {
            self.possession_projectiles[projectile_index].active = false;
            PossessionStep::live(false)
        } else {
            PossessionStep::live(true)
        }
    }

    /// Source `CastPlayerFire_65B30 -> sub_65C20` callback for the live
    /// class-9/model-0 flyer. Guidance and collision happen here; RNG, damage,
    /// sound, and the short lifetime belong to the distinct class-10 impact.
    /// A failed impact allocation leaves the flyer live at the terminal
    /// position so the next scheduled callback retries the constructor.
    pub(crate) fn step_fireball_projectile_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        imported_entities: &[EntitySnapshot],
    ) -> FireballStep {
        self.advance_fireball_projectile_slot(source_slot, terrain, imported_entities, false)
    }

    pub(crate) fn advance_fireball_projectile_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        imported_entities: &[EntitySnapshot],
        defer_birth: bool,
    ) -> FireballStep {
        let step = self
            .evaluate_fireball(source_slot, terrain, imported_entities, None, false, None)
            .expect("isolated Fireball fixture supplies its target views")
            .apply(self);
        // Production publishes movement through the arena. Isolated fixtures
        // only have the economy's map chains.
        if step.live && step.pending_birth != Some(FireballBirth::Ash) {
            let projectile = self
                .fireball_projectiles
                .iter()
                .find(|row| row.active && row.source_entity_index == source_slot)
                .unwrap();
            let synced = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: projectile.position.x,
                y: projectile.position.y,
            });
            if step.reflection.is_some() {
                synced.expect("live reflected Fireball retains its arena map slot");
            }
        }
        if defer_birth {
            step
        } else {
            self.complete_test_fireball_birth(source_slot, terrain, step)
        }
    }

    /// Isolated fixtures have no source arena. Production births are fulfilled
    /// only by effects::step_fireball_source through the canonical allocator.
    fn complete_test_fireball_birth(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        step: FireballStep,
    ) -> FireballStep {
        let Some(birth) = step.pending_birth else {
            return step;
        };
        let projectile_index = self
            .fireball_projectiles
            .iter()
            .position(|row| row.active && row.source_entity_index == source_slot)
            .expect("pending test Fireball birth retains its flyer");
        let mut projectile = self.fireball_projectiles[projectile_index];
        let incoming_velocity = step.incoming_velocity;
        let collision_slot = step.collision_target;
        let voxel_contact = step.voxel_contact;
        if birth == FireballBirth::Ash {
            if let Some(splash) =
                self.allocate_authored_model5_water_splash(projectile.position, terrain)
            {
                if let Some(row) = self
                    .authored_model5_water_splashes
                    .iter_mut()
                    .find(|row| row.source_entity_index == splash.source_entity_index)
                {
                    row.entity_id = projectile.owner_entity_index;
                }
                self.source_owner
                    .insert(splash.source_entity_index, projectile.owner_entity_index);
            }
            projectile.active = false;
            projectile.drawing_disabled = true;
            self.fireball_projectiles[projectile_index] = projectile;
            return FireballStep {
                captured_holder: None,
                accuracy: None,
                live: false,
                impact_slot: None,
                reflection: None,
                pending_birth: None,
                direct_hit_owner: None,
                direct_hit_family: None,
                collision_target: None,
                incoming_velocity,
                voxel_contact: None,
            };
        }
        let impact_slot = if projectile.origin == FireballProjectileOrigin::Eruption {
            self.allocate_authored_model17(u16::MAX, projectile.position, terrain)
                .map(|birth| {
                    let slot = birth.source_entity_index;
                    if let Some(source) = self
                        .authored_model17
                        .iter_mut()
                        .find(|row| row.source_entity_index == slot)
                    {
                        source.entity_id = projectile.owner_entity_index;
                    }
                    self.source_owner
                        .insert(slot, projectile.owner_entity_index);
                    slot
                })
        } else {
            self.allocate_class10_model0_effect(
                projectile.source_entity_index,
                projectile.owner_entity_index,
                projectile.yaw,
                projectile.pitch,
                projectile.position,
                projectile.source_subspell_index,
                0,
                0x0002_0000,
                128,
                128,
            )
        };
        if impact_slot.is_some() {
            let projectile = &mut self.fireball_projectiles[projectile_index];
            projectile.active = false;
            projectile.drawing_disabled = true;
        }
        FireballStep {
            captured_holder: None,
            accuracy: None,
            live: impact_slot.is_none(),
            impact_slot,
            reflection: None,
            pending_birth: None,
            direct_hit_owner: impact_slot
                .and(collision_slot)
                .map(|_| projectile.owner_entity_index),
            direct_hit_family: None,
            collision_target: impact_slot.and(collision_slot),
            incoming_velocity,
            voxel_contact,
        }
    }

    #[cfg(test)]
    pub(crate) fn composite_castle_construction_footprint(
        &self,
        stage: u8,
    ) -> Option<CastleBuildFootprint> {
        let current = self.castle_stage_footprints.get(&stage)?;
        let current_width = i32::from(current.width);
        let current_height = i32::from(current.height);
        let mut payload =
            vec![0xff_u8; usize::from(current.width) * usize::from(current.height) * 2];

        // 37BC0 clears a current-stage word buffer, then centers BUILD[1]
        // through BUILD[current stage] into it.  The qualified Level 2
        // records are square, while these explicit width/height offsets keep
        // the source tuple contract clear for later non-square records.
        for prior_stage in 1..=stage {
            let prior = self.castle_stage_footprints.get(&prior_stage)?;
            let row_offset = (current_height >> 1) - (i32::from(prior.height) >> 1);
            let column_offset = (current_width >> 1) - (i32::from(prior.width) >> 1);
            for source_row in 0..prior.height {
                for source_column in 0..prior.width {
                    let destination_row = row_offset + i32::from(source_row);
                    let destination_column = column_offset + i32::from(source_column);
                    if !(0..current_height).contains(&destination_row)
                        || !(0..current_width).contains(&destination_column)
                    {
                        return None;
                    }
                    let source_cell = prior.cells()[usize::from(source_row)
                        * usize::from(prior.width)
                        + usize::from(source_column)];
                    let destination = (usize::try_from(destination_row).ok()?
                        * usize::from(current.width)
                        + usize::try_from(destination_column).ok()?)
                        * 2;
                    // Material and height are separate source writes. A
                    // later ff component leaves the earlier stamped
                    // component in the composite, while a real component
                    // overwrites it. The ff/ff sentinel remains the existing
                    // apply_castle_update no-op for an untouched word.
                    if source_cell[0] != 0xff {
                        payload[destination] = source_cell[0];
                    }
                    if source_cell[1] != 0xff {
                        payload[destination + 1] = source_cell[1];
                    }
                }
            }
        }

        CastleBuildFootprint::from_owner_cells(
            current.index,
            current.width,
            current.height,
            &payload,
        )
        .ok()
    }

    /// Advance one live Level 2 mana-sphere source row through the same
    /// gravity, ground-bounce, slope impulse, map-chain, and merge order as
    /// the authored Level 1 source action.  This is intentionally a small
    /// production handler: carrier attraction and possession mailbox input
    /// remain separate source actions, while this method makes the dynamic
    /// arena row itself stateful and reclaimable by the outer dispatcher.
    #[cfg(test)]
    pub fn step_mana_sphere_slot(
        &mut self,
        sphere_slot: u16,
        terrain: &SessionTerrain,
        entities: &mut [crate::native_world::EntitySnapshot],
        color_base_for_owner: impl Fn(u16) -> u16,
    ) -> bool {
        let attraction_target = self
            .spheres
            .iter()
            .find(|sphere| {
                sphere.active
                    && sphere.source_entity_index == sphere_slot
                    && sphere.control_flags & 0x800 == 0
            })
            .map(|sphere| sphere.attraction_source_entity_index)
            .filter(|slot| *slot != 0)
            .and_then(|slot| {
                let arena = crate::campaign::source_arena::SourceArena::new(
                    entities.to_vec().into_boxed_slice(),
                    self.clone(),
                );
                crate::native_world::source_target::read(&arena, Default::default(), slot)
                    .expect("test sphere attraction has its current source carrier")
                    .map(|target| target.position)
                    .or_else(|| arena.entities.first().map(|sentinel| sentinel.position))
            });
        self.step_mana_sphere_slot_with_owner_resources(
            sphere_slot,
            terrain,
            entities,
            color_base_for_owner,
            |economy, rows, slot| economy.current_owner_resources(rows, slot),
            attraction_target,
        )
    }

    /// Advance one live Castle model-3/action-9 holder through the proven
    /// class-3 branch of `AddBallon_60AB0`.  `sub_5FF50` installs the Castle
    /// root in the holder's raw `word_0x96_150`; the root `level` is the
    /// target `dword_0x10_16` range multiplier.  Sphere/class-10 targets and
    /// the deeper combat/spell callbacks remain deliberately outside this
    /// typed handler.
    #[cfg(test)]
    pub fn step_castle_defender_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        self.step_castle_defender_slot_with_consumer(
            source_slot,
            terrain,
            &mut EconomyCollectorTestConsumer,
        )
    }

    #[cfg(test)]
    pub(crate) fn select_castle_defender_sphere(
        &self,
        holder_position: Position,
        holder_id_entity_index: u16,
        exclude_one: u16,
        exclude_two: u16,
    ) -> Option<u16> {
        self.select_castle_defender_sphere_with_consumer(
            holder_position,
            holder_id_entity_index,
            exclude_one,
            exclude_two,
            &|_: &mut WorldObjectState, _: CastleState| {},
        )
    }

    /// Bounded `sub_5FF50` maintenance after a Castle stage transition.
    /// Existing model-3 action-9 holders are retained in source order, dead
    /// or excess holders are transformed and hidden for the following-pass
    /// reclaim, and missing slots are replaced until the `sub_60400` stage
    /// count is met. This keeps allocator fallback deterministic without
    /// importing the full combat targeting arbitration; model-15 auxiliary
    /// relation creation and fixed tail bounds are represented below.
    #[cfg(test)]
    pub(crate) fn maintain_castle_defenders(&mut self, castle_slot: u16, terrain: &SessionTerrain) {
        if let Some(snapshot) = self.castle_at(castle_slot).copied() {
            self.maintain_castle_defenders_with_consumer(
                snapshot,
                terrain,
                &|_: &mut WorldObjectState, _: CastleState| {},
            );
        }
    }

    /// Advance the bounded Castle root action. This follows the source state
    /// table in `BeginOfCastleCreation_5FA70`: states 0/3 allocate a class-10
    /// model-42 child, state 4 scans for that child, and state 5 allocates the
    /// model-41 child. The model-42 allocation is atomic; the bounded
    /// model-79 stage-controller loop may commit a partial chain when the
    /// source arena exhausts.
    #[cfg(test)]
    pub fn step_castle_action(
        &mut self,
        castle_slot: u16,
        terrain: &mut SessionTerrain,
        reset_free_slots: &[u16],
    ) -> bool {
        self.step_castle_action_with_final_loss(
            castle_slot,
            terrain,
            reset_free_slots,
            &mut |_, _| {},
        )
    }

    /// The caller owns player inventory and raw holder rows. Invoke its
    /// final-loss operation at the source point inside `sub_605E0`, before
    /// the Castle relation/root are removed and the `sub_5FCA0` tail runs.
    #[cfg(test)]
    pub(crate) fn step_castle_action_with_final_loss(
        &mut self,
        castle_slot: u16,
        terrain: &mut SessionTerrain,
        reset_free_slots: &[u16],
        on_final_loss: &mut dyn FnMut(&mut WorldObjectState, CastleState),
    ) -> bool {
        let class3_slots = self
            .live_castles()
            .map(|castle| castle.source_entity_index)
            .collect::<Vec<_>>();
        let site_clear = self.castle_at(castle_slot).is_none_or(|castle| {
            castle.action != 5
                || castle.build_state != 0
                || castle.level == 0
                || self.castle_upgrade_site_checks(castle_slot, terrain, &class3_slots, &[])[1]
        });
        let mut consumer =
            |economy: &mut WorldObjectState, castle: CastleState| on_final_loss(economy, castle);
        self.step_castle_action_with_site(
            castle_slot,
            terrain,
            reset_free_slots,
            site_clear,
            &mut consumer,
        )
    }
}
