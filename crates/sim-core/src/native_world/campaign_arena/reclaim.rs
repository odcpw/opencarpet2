//! Source-boundary reclamation.
use crate::native_world::*;

impl WorldObjectState {
    pub fn reclaim_inactive_slots(&mut self) {
        self.reclaim_inactive_slots_with_policy(true, true);
    }

    /// Reclaim inactive rows at the following `UpdateEntities_57730`
    /// prologue. Callback-hidden rows remain allocated and map-linked through
    /// the remainder of their dispatch pass.
    pub(crate) fn reclaim_inactive_slots_at_source_boundary(&mut self) {
        self.reclaim_inactive_slots_with_policy(true, true);
    }

    /// Reclaim a phase-zero Bee hidden during the preceding source pass. This
    /// is deliberately before the next cursor snapshot and after the prior
    /// pass's event tail, matching the source's following-pass `sub_57F20`.
    pub(in crate::native_world) fn reclaim_deferred_bee_creatures_at_source_boundary(&mut self) {
        let reclaimed_bees = self
            .bee_creatures
            .iter()
            .filter(|source| {
                !source.drawing_enabled
                    && self
                        .deferred_bee_reclaims
                        .contains(&source.source_entity_index)
            })
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.bee_creatures.retain(|source| {
            source.drawing_enabled
                || !self
                    .deferred_bee_reclaims
                    .contains(&source.source_entity_index)
        });
        for (slot, entity_rng) in reclaimed_bees {
            self.deferred_bee_reclaims.remove(&slot);
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
    }

    #[must_use]
    pub(in crate::native_world) fn is_deferred_bee_reclaim(&self, source_slot: u16) -> bool {
        self.deferred_bee_reclaims.contains(&source_slot)
    }

    /// Reclaim Archer roots and class-9/model-13 children disabled during the
    /// preceding UpdateEntities scan. Invalid child selector 9:37 and the
    /// root KillArcher callback both leave their numeric rows allocated for
    /// the remainder of the pass.
    pub(in crate::native_world) fn reclaim_hidden_archer_rows_at_source_boundary(&mut self) {
        let hidden_roots = self
            .authored_class5
            .iter()
            .filter(|source| {
                source.active
                    && source.model == crate::native_world::creatures::archer::mc2::ARCHER_MODEL
                    && !source.drawing_enabled
            })
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5.retain(|source| {
            source.model != crate::native_world::creatures::archer::mc2::ARCHER_MODEL || source.drawing_enabled
        });
        self.authored_class5_archer.retain(|state| {
            !hidden_roots
                .iter()
                .any(|(source_slot, _)| *source_slot == state.source_entity_index)
        });

        let hidden_children = self
            .authored_class5_archer_children
            .iter()
            .filter(|child| child.active && !child.drawing_enabled)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5_archer_children
            .retain(|child| child.drawing_enabled);

        let mut hidden_rows = hidden_roots
            .into_iter()
            .chain(hidden_children)
            .collect::<Vec<_>>();
        hidden_rows.sort_unstable_by_key(|(slot, _)| *slot);
        for (slot, entity_rng) in hidden_rows {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
    }

    /// Reclaim Worm roots and bodies whose independent action-29 callback (or
    /// invalid predecessor check) disabled drawing during the prior source
    /// pass. The fixed rows remain active and map-linked through their common
    /// epilogue, then this following-boundary service unlinks and releases
    /// them in numeric-slot order.
    pub(in crate::native_world) fn reclaim_hidden_worm_rows_at_source_boundary(&mut self) {
        let hidden_roots = self
            .authored_class5
            .iter()
            .filter(|source| source.active && source.model == 3 && !source.drawing_enabled)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5
            .retain(|source| source.model != 3 || source.drawing_enabled);
        self.authored_class5_model3.retain(|state| {
            !hidden_roots
                .iter()
                .any(|(slot, _)| *slot == state.source_entity_index)
        });

        let hidden_children = self
            .authored_class5_model3_children
            .iter()
            .filter(|child| child.active && !child.drawing_enabled)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5_model3_children
            .retain(|child| child.drawing_enabled);

        let mut hidden = hidden_roots
            .into_iter()
            .chain(hidden_children)
            .collect::<Vec<_>>();
        hidden.sort_unstable_by_key(|(slot, _)| *slot);
        for (slot, entity_rng) in hidden {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
    }

    /// Apply UpdateEntities' invalid-selector branch to the retained Archer
    /// projectile. There is no callback and therefore no phase/byte-0x3E
    /// epilogue on this visit.
    pub(in crate::native_world) fn hide_authored_class5_archer_child_invalid_selector(
        &mut self,
        source_slot: u16,
    ) -> bool {
        let Some(child) = self
            .authored_class5_archer_children
            .iter_mut()
            .find(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        child.drawing_enabled = false;
        true
    }

    /// The engine bounds invalid selectors instead of indexing beyond the
    /// pinned class-10 table (which has no action205 callback). Like the
    /// existing Archer policy, hide now without a callback/phase epilogue;
    /// the following source boundary owns unlink and reclaim.
    pub(in crate::native_world) fn hide_dynamic_invalid_selector(&mut self, source_slot: u16) -> bool {
        if let Some(sphere) = self
            .spheres
            .iter_mut()
            .find(|sphere| sphere.active && sphere.source_entity_index == source_slot)
        {
            sphere.control_flags |= ENTITY_DRAW_DISABLED_BIT;
            sphere.pending_delete = true;
            return true;
        }
        self.hide_authored_class5_archer_child_invalid_selector(source_slot)
    }

    pub(in crate::native_world) fn reclaim_inactive_slots_with_policy(
        &mut self,
        defer_bee_creatures: bool,
        at_source_boundary: bool,
    ) {
        if at_source_boundary {
            // DisableEntityDrawing04 hides this occupant for the remainder of
            // its visit. UpdateEntities reclaims it at the next pass boundary.
            macro_rules! expire_hidden_effects {
                ($rows:expr) => {
                    for row in &mut $rows {
                        if row.control_flags & 0x400 != 0 {
                            row.active = false;
                        }
                    }
                };
            }
            expire_hidden_effects!(self.authored_model1);
            expire_hidden_effects!(self.authored_model5_water_splashes);
            expire_hidden_effects!(self.authored_model6);
            expire_hidden_effects!(self.authored_model13);
            expire_hidden_effects!(self.authored_model59);
            expire_hidden_effects!(self.model13_spawned_children);
            expire_hidden_effects!(self.model59_smoke_children);
            expire_hidden_effects!(self.model17_spawned_children);
            expire_hidden_effects!(self.authored_model17);
            expire_hidden_effects!(self.authored_model76);
            expire_hidden_effects!(self.model76_children);
            expire_hidden_effects!(self.player_death_markers);
        }
        // Castle projectiles are disabled by their source callback and
        // reclaimed only by reclaim_hidden_castle_rows_at_source_boundary at
        // the following UpdateEntities prologue. Same-pass reclamation would
        // erase a blocked flyer before the source cursor can observe the
        // hidden row's reserved slot.
        let reclaimed_carriers = self
            .carriers
            .iter()
            .filter(|carrier| !carrier.active)
            .map(|carrier| (carrier.source_entity_index, carrier.entity_rng))
            .collect::<Vec<_>>();
        self.carriers.retain(|carrier| carrier.active);
        for (slot, entity_rng) in reclaimed_carriers {
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed = self
            .spheres
            .iter()
            .filter(|sphere| {
                !sphere.active
                    || (at_source_boundary && sphere.control_flags & ENTITY_DRAW_DISABLED_BIT != 0)
            })
            .map(|sphere| {
                (
                    sphere.source_entity_index,
                    sphere.entity_rng,
                    possession_guidance_target_top(sphere),
                )
            })
            .collect::<Vec<_>>();
        self.spheres.retain(|sphere| {
            sphere.active
                && (!at_source_boundary || sphere.control_flags & ENTITY_DRAW_DISABLED_BIT == 0)
        });
        for (slot, entity_rng, target_top) in reclaimed {
            // `sub_57F20` frees the slot but leaves its fixed entity record in
            // place until `NewEvent` overwrites it. An already-guided flyer
            // therefore continues `sub_65610` against this stale transform.
            self.possession_guidance_stale_records
                .insert(slot, target_top);
            self.release_slot(slot, Some(entity_rng));
        }
        // A model-1 burst disabled by its callback remains reserved for the
        // rest of that source pass. The next pass prologue owns its unlink
        // and release through reclaim_death_burst_rows_at_source_boundary.
        let reclaimed_markers = self
            .player_death_markers
            .iter()
            .filter(|marker| !marker.active)
            .map(|marker| (marker.source_entity_index, marker.entity_rng))
            .collect::<Vec<_>>();
        self.player_death_markers.retain(|marker| marker.active);
        for (slot, entity_rng) in reclaimed_markers {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_spell_replacements = self
            .spell_replacements
            .iter()
            .filter(|replacement| !replacement.active)
            .map(|replacement| (replacement.source_entity_index, replacement.entity_rng))
            .collect::<Vec<_>>();
        self.spell_replacements
            .retain(|replacement| replacement.active);
        for (slot, entity_rng) in reclaimed_spell_replacements {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_spell_pickups = self
            .spell_pickups
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.spell_pickups.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_spell_pickups {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_speed_trails = self
            .speed_trails
            .iter()
            .filter(|trail| !trail.active)
            .map(|trail| (trail.source_entity_index, trail.entity_rng))
            .collect::<Vec<_>>();
        self.speed_trails.retain(|trail| trail.active);
        for (slot, entity_rng) in reclaimed_speed_trails {
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_terrain_strip_triggers = self
            .terrain_strip_close_triggers
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.terrain_strip_close_triggers
            .retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_terrain_strip_triggers {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model1 = self
            .authored_model1
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model1.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model1 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model45 = self
            .authored_model45
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model45.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model45 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model13 = self
            .authored_model13
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model13.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model13 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_bees = self
            .bee_creatures
            .iter()
            .filter(|source| {
                !source.active
                    && (!defer_bee_creatures
                        || !self
                            .deferred_bee_reclaims
                            .contains(&source.source_entity_index))
            })
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.bee_creatures.retain(|source| {
            source.active
                || (defer_bee_creatures
                    && self
                        .deferred_bee_reclaims
                        .contains(&source.source_entity_index))
        });
        for (slot, entity_rng) in reclaimed_bees {
            self.deferred_bee_reclaims.remove(&slot);
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        if at_source_boundary {
            let reclaimed_switch_producers = self
                .authored_switch_producers
                .iter()
                .filter(|source| !source.active || !source.drawing_enabled)
                .map(|source| (source.source_entity_index, source.entity_rng))
                .collect::<Vec<_>>();
            self.authored_switch_producers
                .retain(|source| source.active && source.drawing_enabled);
            for (slot, entity_rng) in reclaimed_switch_producers {
                let _ = self.map_chains.sync_entity(RenderableMapSeed {
                    entity_index: slot,
                    active: false,
                    x: 0,
                    y: 0,
                });
                self.release_slot(slot, Some(entity_rng));
            }
        }
        let reclaimed_trees = self
            .authored_trees
            .iter()
            .filter(|source| {
                !source.active
                    || (at_source_boundary
                        && (!source.drawing_enabled
                            || source.control_flags & crate::campaign::source_record::SOURCE_DISABLED_FLAG
                                != 0))
            })
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_trees.retain(|source| {
            source.active
                && (!at_source_boundary
                    || (source.drawing_enabled
                        && source.control_flags & crate::campaign::source_record::SOURCE_DISABLED_FLAG == 0))
        });
        for (slot, entity_rng) in reclaimed_trees {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        if at_source_boundary {
            let reclaimed_model32 = self
                .authored_model32
                .iter()
                .filter(|source| !source.active)
                .map(|source| (source.source_entity_index, source.entity_rng))
                .collect::<Vec<_>>();
            self.authored_model32.retain(|source| source.active);
            for (slot, entity_rng) in reclaimed_model32 {
                let _ = self.map_chains.sync_entity(RenderableMapSeed {
                    entity_index: slot,
                    active: false,
                    x: 0,
                    y: 0,
                });
                self.release_slot(slot, Some(entity_rng));
            }
        }
        let reclaimed_model59 = self
            .authored_model59
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model59.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model59 {
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model59_smoke_children = self
            .model59_smoke_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.model59_smoke_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model59_smoke_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model53 = self
            .authored_model53
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model53.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model53 {
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model5_water_splashes = self
            .authored_model5_water_splashes
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model5_water_splashes
            .retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model5_water_splashes {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model13_children = self
            .model13_spawned_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.model13_spawned_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model13_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model6 = self
            .authored_model6
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model6.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model6 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model6_children = self
            .model6_spawned_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.model6_spawned_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model6_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model17 = self
            .authored_model17
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model17.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model17 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model17_children = self
            .model17_spawned_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.model17_spawned_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model17_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model22 = self
            .fields
            .authored_model22
            .iter()
            .filter(|source| !source.active || source.control_flags & ENTITY_DRAW_DISABLED_BIT != 0)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.fields
            .authored_model22
            .retain(|source| source.active && source.control_flags & ENTITY_DRAW_DISABLED_BIT == 0);
        for (slot, entity_rng) in reclaimed_model22 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model22_children = self
            .fields
            .model22_spawned_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.fields
            .model22_spawned_children
            .retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model22_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model76 = self
            .authored_model76
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_model76.retain(|source| source.active);
        for (slot, entity_rng) in reclaimed_model76 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model76_children = self
            .model76_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.model76_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_model76_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_model76_tails = self
            .model76_tail_spawns
            .iter()
            .filter(|tail| !tail.active)
            .map(|tail| (tail.source_entity_index, tail.entity_rng))
            .collect::<Vec<_>>();
        self.model76_tail_spawns.retain(|tail| tail.active);
        for (slot, entity_rng) in reclaimed_model76_tails {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_class14 = self
            .authored_class14
            .iter()
            .filter(|source| !source.active || !source.drawing_enabled)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class14
            .retain(|source| source.active && source.drawing_enabled);
        for (slot, entity_rng) in reclaimed_class14 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let inactive_class5_roots = self
            .authored_class5
            .iter()
            .filter(|source| !source.active)
            .map(|source| source.source_entity_index)
            .collect::<BTreeSet<_>>();
        // Worm body rows own independent action-29 phase gates. A hidden root
        // must not atomically erase body rows which have not yet reached their
        // own KillEntity callback.
        for part in &mut self.authored_dragon_parts {
            if inactive_class5_roots.contains(&part.parent_entity_index) {
                part.active = false;
            }
        }
        for child in &mut self.authored_class5_archer_children {
            if inactive_class5_roots.contains(&child.parent_entity_index) {
                child.active = false;
            }
        }
        let reclaimed_class5_archer_children = self
            .authored_class5_archer_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5_archer_children
            .retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_class5_archer_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_dragon_parts = self
            .authored_dragon_parts
            .iter()
            .filter(|part| !part.active)
            .map(|part| (part.source_entity_index, part.entity_rng))
            .collect::<Vec<_>>();
        self.authored_dragon_parts.retain(|part| part.active);
        for (slot, entity_rng) in reclaimed_dragon_parts {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_class5_model3_children = self
            .authored_class5_model3_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5_model3_children
            .retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_class5_model3_children {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_class5 = self
            .authored_class5
            .iter()
            .filter(|source| !source.active)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.authored_class5.retain(|source| source.active);
        let live_class5_slots = self
            .authored_class5
            .iter()
            .map(|source| source.source_entity_index)
            .collect::<BTreeSet<_>>();
        self.authored_class5_runtime
            .retain(|state| live_class5_slots.contains(&state.source_entity_index));
        self.authored_fireflies
            .retain(|state| live_class5_slots.contains(&state.source_entity_index));
        self.authored_dragons
            .retain(|state| live_class5_slots.contains(&state.source_entity_index));
        self.authored_class5_model3
            .retain(|state| live_class5_slots.contains(&state.source_entity_index));
        self.authored_class5_archer
            .retain(|state| live_class5_slots.contains(&state.source_entity_index));
        for (slot, entity_rng) in reclaimed_class5 {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_house_residents = self
            .house_residents
            .iter()
            .filter(|source| !source.active || !source.drawing_enabled)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        self.house_residents
            .retain(|source| source.active && source.drawing_enabled);
        for (slot, entity_rng) in reclaimed_house_residents {
            self.map_chains.set_map_entity_unlink(slot);
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_beyond_sight_effects = self
            .beyond_sight_effects
            .iter()
            .filter(|effect| !effect.active)
            .map(|effect| (effect.source_entity_index, effect.entity_rng))
            .collect::<Vec<_>>();
        self.beyond_sight_effects.retain(|effect| effect.active);
        for (slot, entity_rng) in reclaimed_beyond_sight_effects {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_mana_attraction = self
            .mana_attraction_fields
            .iter()
            .filter(|field| !field.active)
            .map(|field| (field.source_entity_index, field.entity_rng))
            .collect::<Vec<_>>();
        self.mana_attraction_fields.retain(|field| field.active);
        for (slot, entity_rng) in reclaimed_mana_attraction {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_children = self
            .castle_children
            .iter()
            .filter(|child| !child.active)
            .map(|child| (child.source_entity_index, child.entity_rng))
            .collect::<Vec<_>>();
        let reclaimed_defenders = self
            .castle_defenders
            .iter()
            .filter(|row| !row.active || row.reclaimable())
            .map(|row| (row.source_entity_index, row.entity_rng))
            .collect::<Vec<_>>();
        self.castle_defenders
            .retain(|row| row.active && !row.reclaimable());
        for (slot, rng) in reclaimed_defenders {
            self.map_chains.set_map_entity_unlink(slot);
            self.release_slot(slot, Some(rng));
        }
        self.castle_children.retain(|child| child.active);
        for (slot, entity_rng) in reclaimed_children {
            self.release_slot(slot, Some(entity_rng));
        }
        let reclaimed_castles: Vec<_> = self
            .castle
            .iter()
            .filter(|castle| !castle.active)
            .map(|castle| (castle.source_entity_index, castle.slot_generation))
            .collect();
        self.castle.retain(|castle| castle.active);
        for (slot, generation) in reclaimed_castles {
            if self.slot_generation(slot) != generation {
                continue;
            }
            self.source_rng.remove(&slot);
            self.castle_links.retain(|_, link| link.1 != slot);
            self.release_slot(slot, None);
        }
        self.refresh_owner_mana_rows();
    }
}
