//! Castle auxiliary membership, child scheduling and reclaim.

use super::castle_projectile::CastleUpgradeVisit;
use super::castle_terrain::castle_model41_msprd_rect;
use crate::native_world::*;

/// Frozen source-list handles; pointed-to state is resolved live per callback.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct CastleAuxiliaryMembership {
    pub(super) replacement_list_epoch: u32,
    pub(super) class3_source_slots: Vec<crate::campaign::source_arena::SourceEntityHandle>,
    pub(super) model15_source_slots: Vec<crate::campaign::source_arena::SourceEntityHandle>,
    pub(super) class5_source_slots: Vec<crate::campaign::source_arena::SourceEntityHandle>,
}

impl WorldObjectState {
    /// Apply the generation-time `ApplyEvents_498A0` terminal branch to one
    /// typed Castle child. The source does not dispatch a model callback for
    /// class-5/model-15 or class-10/model-41/42/43/79 rows in the terminal
    /// matrix: it sets the drawing disable bit, advances byte 0x3E for the
    /// class-10 row, and immediately calls `sub_57F20`, which unlinks the map
    /// row and returns the entity to the `NewEvent_4A050` free stack. A live
    /// model-79/action-0x56 row is handled separately when it is dispatched
    /// through its action table; this method represents the terminal matrix.
    pub fn applyevents_terminal_reclaim_castle_child(
        &mut self,
        source_slot: u16,
    ) -> Option<CastleChild> {
        let Some(child_index) = self.castle_children.iter().position(|child| {
            child.active
                && child.source_entity_index == source_slot
                && child.source_class == 10
                && matches!(child.model, 41 | 42 | 43 | 79)
        }) else {
            return None;
        };
        let mut child = self.castle_children.remove(child_index);
        // ApplyEvents advances byte_0x3E_62 for class-10 terminal rows before
        // the same-visit sub_57F20 reclaim. Preserve that source write even
        // though the row is immediately returned to the free stack.
        if child.source_class == 10 {
            child.source_byte_3e = child.source_byte_3e.wrapping_add(1);
        }
        child.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        child.active = false;
        self.sync_castle_child_map(child);
        self.release_slot(child.source_entity_index, Some(child.entity_rng));
        Some(child)
    }

    pub(crate) fn allocate_campaign_castle_defender(
        &mut self,
        authored_index: u16,
        position: Position,
        max_life: i32,
    ) -> Option<creatures::creature_15::CastleDefenderState> {
        let slot = self.allocate_slot()?;
        let rng = self.new_event_rng(slot);
        let mut actor = creatures::creature_15::CastleDefenderState::construct(
            slot,
            self.slot_generation(slot),
            rng,
            position,
            &mut self.castle_auxiliary_constructor_phase,
            creatures::creature_15::DefenderOrigin::AuthoredRecord(authored_index),
        );
        actor.max_life = max_life;
        actor.life = max_life;
        self.source_owner.insert(slot, 0);
        self.source_rng.insert(slot, rng);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("authored Castle defender source slot fits map chain");
        self.castle_defenders.push(actor);
        Some(actor)
    }

    pub(crate) fn castle_auxiliary_membership(
        &self,
        entities: &[EntitySnapshot],
    ) -> CastleAuxiliaryMembership {
        let targets = creatures::creature_15::mc2::targets_in_economy(self, entities);
        let mut active_slots = entities
            .iter()
            .filter(|row| row.active)
            .map(|row| row.index)
            .collect::<BTreeSet<_>>();
        active_slots.extend(self.live_arena_slots().into_iter().map(|(slot, _)| slot));
        let handles = |eligible: fn(&creatures::creature_15::DefenderTarget) -> bool| {
            targets
                .iter()
                .filter(|row| active_slots.contains(&row.slot) && row.life >= 0 && eligible(row))
                .map(|row| crate::campaign::source_arena::SourceEntityHandle {
                    source_slot: row.slot,
                    generation: self.slot_generation(row.slot),
                })
                .collect::<Vec<_>>()
        };
        CastleAuxiliaryMembership {
            replacement_list_epoch: self.replacement_list_epoch,
            class3_source_slots: handles(|row| row.class == 3),
            model15_source_slots: handles(|row| {
                row.class == 5 && row.model == 15 && !matches!(row.action, 180 | 232 | 234)
            }),
            class5_source_slots: handles(|row| {
                row.class == 5 && !matches!(row.action, 180 | 232 | 234)
            }),
        }
    }

    pub(crate) fn finish_castle_auxiliary_source_visit(&mut self, source_slot: u16) -> bool {
        if let Some(actor) = self
            .castle_defenders
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == source_slot)
        {
            actor.finish_source_visit();
            let actor = *actor;
            self.source_rng.insert(source_slot, actor.entity_rng);
            return self
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: actor.position.x,
                    y: actor.position.y,
                })
                .is_ok();
        }
        if let Some(arrow) = self
            .authored_class5_archer_children
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == source_slot)
        {
            arrow.source_byte_3e = arrow.source_byte_3e.wrapping_add(1);
            let arrow = *arrow;
            self.source_rng.insert(source_slot, arrow.entity_rng);
            return self
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: arrow.position.x,
                    y: arrow.position.y,
                })
                .is_ok();
        }
        if let Some(burst) = self
            .death_bursts
            .iter_mut()
            .find(|row| row.source_entity_index == source_slot)
        {
            burst.source_byte_3e = burst.source_byte_3e.wrapping_add(1);
            self.source_rng.insert(source_slot, burst.entity_rng);
            return true;
        }
        // Expiry may replace the current row with a class-10 effect. Its
        // source epilogue belongs to that current occupant, not the old actor.
        if let Some(effect) = self
            .model17_spawned_children
            .iter_mut()
            .find(|row| row.source_entity_index == source_slot)
        {
            effect.phase = effect.phase.wrapping_add(1);
            return true;
        }
        self.advance_source_phase_sidecar(source_slot).is_some()
    }

    pub(crate) fn step_castle_defender_with_context(
        &mut self,
        source_slot: u16,
        context: creatures::creature_15::DefenderContext<'_>,
    ) -> Option<creatures::creature_15::DefenderEffects> {
        creatures::creature_15::mc2::step_economy(self, source_slot, context)
    }

    pub(crate) fn step_castle_auxiliary_slot(
        &mut self,
        source_slot: u16,
        entities: &mut [EntitySnapshot],
        membership: &CastleAuxiliaryMembership,
        terrain: &SessionTerrain,
    ) -> bool {
        let targets = creatures::creature_15::mc2::targets_in_economy(self, entities);
        let (class3, model15, class5) = self.castle_auxiliary_live_memberships(membership);
        let context = creatures::creature_15::DefenderContext {
            terrain,
            targets: &targets,
            class3: &class3,
            model15: &model15,
            class5: &class5,
            stage_runtime: None,
        };
        let Some(effects) = self.step_castle_defender_with_context(source_slot, context) else {
            return false;
        };
        if let Some(target) = effects
            .target_music
            .and_then(|slot| entities.get_mut(usize::from(slot)))
        {
            target.apply_source_sub_5ef70();
        }
        self.finish_castle_auxiliary_source_visit(source_slot)
    }

    pub(crate) fn castle_auxiliary_live_memberships(
        &self,
        membership: &CastleAuxiliaryMembership,
    ) -> (Vec<u16>, Vec<u16>, Vec<u16>) {
        let slots = |handles: &[crate::campaign::source_arena::SourceEntityHandle]| {
            if membership.replacement_list_epoch != self.replacement_list_epoch {
                return Vec::new();
            }
            handles
                .iter()
                .filter(|handle| self.slot_generation(handle.source_slot) == handle.generation)
                .map(|handle| handle.source_slot)
                .collect::<Vec<_>>()
        };
        (
            slots(&membership.class3_source_slots),
            slots(&membership.model15_source_slots),
            slots(&membership.class5_source_slots),
        )
    }

    /// Advance one dynamic Castle child through its source callback or the
    /// terminal no-callback branch. Model 79/action 0x56 is owned by
    /// castle_defense over the real SourceArena; model 42/action 44 is owned
    /// by SourceArena::step_castle_build_source; model 41/action 43 is the
    /// MSPRD-backed 377F0 callback. Other terminal rows retain source
    /// disable/reclaim.
    pub(crate) fn step_castle_child_terminal_slot(
        &mut self,
        source_slot: u16,
        entities: &mut [EntitySnapshot],
        auxiliary_membership: &CastleAuxiliaryMembership,
        terrain: &mut SessionTerrain,
    ) -> bool {
        if self
            .castle_defenders
            .iter()
            .any(|row| row.active && row.source_entity_index == source_slot)
        {
            return self.step_castle_auxiliary_slot(
                source_slot,
                entities,
                auxiliary_membership,
                terrain,
            );
        }
        let Some(child_index) = self.castle_children.iter().position(|child| {
            child.active
                && child.source_entity_index == source_slot
                && ((child.source_class == 5 && child.model == 15)
                    || (child.source_class == 10 && matches!(child.model, 41 | 42 | 43)))
        }) else {
            return false;
        };
        let child = self.castle_children[child_index];
        if child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
            && !(child.source_class == 10 && child.model == 43 && child.action == 45)
        {
            // `DisableEntityDrawing04_57F10` leaves the row for the generic
            // `UpdateEntities_57730` hidden-row prepass. That prepass runs
            // before the next dispatch walk, independently of this root.
            return true;
        }
        if child.source_class == 10 && child.model == 43 && child.action == 45 {
            return self.step_castle_upgrade_product(child_index);
        }
        if child.source_class == 10 && child.model == 41 && child.action == 43 {
            if castle_model41_msprd_rect(child.cave_collision_cooldown).is_some() {
                let live = self.step_castle_msprd_child(child_index, terrain);
                // MSPRD uses the same ordinary source callback epilogue as
                // BUILD; hidden-row reclaim is a later source boundary and
                // must not advance this byte a second time.
                if let Some(child) = self.castle_children.get_mut(child_index) {
                    child.source_byte_3e = child.source_byte_3e.wrapping_add(1);
                }
                return live;
            }
            return true;
        }
        self.castle_children[child_index].control_flags |= ENTITY_DRAW_DISABLED_BIT;
        self.applyevents_terminal_reclaim_castle_child(source_slot)
            .is_some()
    }

    /// Reclaim every hidden Castle row at the ordinary source boundary.
    /// `UpdateEntities_57730` scans the whole entity arena before rebuilding
    /// lists or dispatching a root, so this cannot depend on a live Castle
    /// root, model, parent relation, or owner relation. Live BUILD/MSPRD,
    /// controller, defender, auxiliary, and projectile callbacks have already
    /// performed their same-pass epilogue; this sweep only performs the
    /// following-pass `sub_57F20` unlink/free and must not advance byte 0x3E
    /// again. A disabled Castle flyer remains an arena/map-tracked row until
    /// this boundary, just like a hidden Castle child.
    pub(crate) fn reclaim_hidden_castle_rows_at_source_boundary(&mut self) {
        let hidden_slots: Vec<u16> = self
            .castle_children
            .iter()
            .filter(|child| child.active && child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0)
            .map(|child| child.source_entity_index)
            .collect();
        let had_hidden_rows = !hidden_slots.is_empty();
        for source_slot in hidden_slots {
            let Some(child_index) = self
                .castle_children
                .iter()
                .position(|child| child.active && child.source_entity_index == source_slot)
            else {
                continue;
            };
            let mut child = self.castle_children.remove(child_index);
            child.active = false;
            self.sync_castle_child_map(child);
            self.release_slot(child.source_entity_index, Some(child.entity_rng));
        }

        let hidden_projectile_slots: Vec<(u16, u16)> = self
            .castle_projectiles
            .iter()
            .filter(|projectile| !projectile.active && projectile.drawing_disabled)
            .map(|projectile| (projectile.source_entity_index, projectile.entity_rng))
            .collect();
        let had_hidden_projectiles = !hidden_projectile_slots.is_empty();
        self.castle_projectiles
            .retain(|projectile| projectile.active || !projectile.drawing_disabled);
        for (source_slot, entity_rng) in hidden_projectile_slots {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.source_owner.remove(&source_slot);
            self.release_slot(source_slot, Some(entity_rng));
        }
        if had_hidden_rows || had_hidden_projectiles {
            self.refresh_owner_mana_rows();
        }
    }

    pub(crate) fn step_castle_upgrade_product(&mut self, child_index: usize) -> bool {
        let child = self.castle_children[child_index];
        let current_castle_slot = self
            .castle_for_owner(child.id_entity_index)
            .map(|castle| castle.source_entity_index);
        let target = current_castle_slot
            .and_then(|slot| self.castle_at(slot))
            .map(|castle| {
                (
                    castle.position,
                    crate::combat::area::Shape {
                        vertical_offset: castle.shift_yaw,
                        half_width: castle.shift_pitch,
                        half_depth: castle.shift_roll,
                        half_height: castle.shift_fov,
                    },
                )
            });
        let visit = self.step_castle_upgrade_product_with_target(child.source_entity_index, target);
        if let Some(castle) = current_castle_slot.and_then(|slot| self.castle_entry_mut(slot)) {
            if visit.hit_owner.is_some() {
                castle.source_word_80 = child.id_entity_index;
                castle.source_word_7c = 10;
            } else if visit.clear_holder_owner.is_some() {
                castle.upgrade_holder_clear_pending = true;
            }
        }
        visit.live
    }

    /// 389F0 tests the current fixed-address occupant supplied by the arena,
    /// including the zero sentinel. Its caller applies the returned mailbox or
    /// holder update to that same current source record.
    pub(crate) fn step_castle_upgrade_product_with_target(
        &mut self,
        source_slot: u16,
        target: Option<(Position, crate::combat::area::Shape)>,
    ) -> CastleUpgradeVisit {
        let Some(child_index) = self.castle_children.iter().position(|child| {
            child.active
                && child.source_entity_index == source_slot
                && child.source_class == 10
                && child.model == 43
                && child.action == 45
        }) else {
            return CastleUpgradeVisit {
                live: false,
                hit_owner: None,
                clear_holder_owner: None,
            };
        };
        let prior = self.castle_children[child_index];
        let first_visit = prior.life >= 0 && prior.control_flags & 2 == 0;
        let hit = first_visit
            && target.is_some_and(|(position, shape)| {
                model76_sub106c0_matches(
                    position,
                    shape.vertical_offset,
                    shape.half_width,
                    shape.half_depth,
                    shape.half_height,
                    prior.position,
                    prior.yaw.cast_signed(),
                    prior.roll.cast_signed(),
                    prior.roll.cast_signed(),
                    prior.roll.cast_signed(),
                )
            });
        let child = {
            let child = &mut self.castle_children[child_index];
            child.life = child.life.wrapping_sub(1);
            child.source_dword_10 = child.source_dword_10.wrapping_add(1);
            child.control_flags |= ENTITY_DRAW_DISABLED_BIT;
            // `sub_389F0` only calls DisableEntityDrawing04_57F10. The live
            // UpdateEntities row remains mapped until the next source-pass
            // prologue performs the later `sub_57F20` reclaim.
            if first_visit {
                child.control_flags |= 0x2;
            }
            child.source_byte_3e = child.source_byte_3e.wrapping_add(1);
            child.active = true;
            *child
        };
        self.sync_castle_child_map(child);
        CastleUpgradeVisit {
            live: true,
            hit_owner: hit.then_some(child.id_entity_index),
            clear_holder_owner: (first_visit && !hit).then_some(child.id_entity_index),
        }
    }

    /// A 389F0 visit without a current Castle cannot attach its missed-hit
    /// notification to a root. The source caller still clears the caster's
    /// current holder in that same visit.
    pub(crate) fn castle_upgrade_product_missing_root_owner(&self, slot: u16) -> Option<u16> {
        let child = self.castle_children.iter().find(|child| {
            child.active
                && child.source_entity_index == slot
                && child.model == 43
                && child.action == 45
                && child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0
        })?;
        self.castle_for_owner(child.id_entity_index)
            .is_none()
            .then_some(child.id_entity_index)
    }

    /// UpdateEntities' source-pass prologue reclaims a previously hidden
    /// class-10/model-43/action-45 upgrade product. The landing callback is
    /// intentionally live for the remainder of that pass so the row remains
    /// mapped and unavailable to the free stack until this boundary.
    pub fn reclaim_castle_upgrade_products_at_source_boundary(&mut self) {
        let mut reclaimed = Vec::new();
        self.castle_children.retain(|child| {
            let reclaim = child.active
                && child.source_class == 10
                && child.model == 43
                && child.action == 45
                && child.control_flags & ENTITY_DRAW_DISABLED_BIT != 0;
            if reclaim {
                reclaimed.push(*child);
            }
            !reclaim
        });
        for child in reclaimed {
            self.sync_castle_child_map(CastleChild {
                active: false,
                ..child
            });
            self.release_slot(child.source_entity_index, Some(child.entity_rng));
        }
    }
}
