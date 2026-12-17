//! Slot allocation, replacement, and reset.
use crate::native_world::*;

impl WorldObjectState {
    #[cfg(test)]
    pub(crate) fn from_parts(
        terrain: SessionTerrain,
        entities: &[EntitySnapshot],
        player_mana: i32,
        player_model: u8,
        player_terrain_flags: u8,
        player_spell_slot_2: u16,
        global_rng: u32,
    ) -> Result<Self> {
        Self::from_parts_with_castle_stage_footprints(
            terrain,
            entities,
            player_mana,
            player_model,
            player_terrain_flags,
            player_spell_slot_2,
            global_rng,
            BTreeMap::new(),
            None,
        )
    }

    pub(crate) fn from_parts_with_castle_stage_footprints(
        terrain: SessionTerrain,
        entities: &[EntitySnapshot],
        player_mana: i32,
        player_model: u8,
        player_terrain_flags: u8,
        player_spell_slot_2: u16,
        global_rng: u32,
        castle_stage_footprints: BTreeMap<u8, CastleBuildFootprint>,
        constructor_counters: Option<&[u8; 29]>,
    ) -> Result<Self> {
        // Legacy captures retain their old initialization; v2 captures supply
        // the actual remc2 reset state rather than inferring it from live rows.
        let counters = constructor_counters.copied().unwrap_or([0; 29]);
        let mut free_slots = entities
            .iter()
            .filter(|entity| is_free_reset_slot(entity))
            .map(|entity| entity.index)
            .collect::<Vec<_>>();
        free_slots.sort_unstable_by(|left, right| right.cmp(left));
        let slot_rng = entities
            .iter()
            .filter(|entity| !entity.active && entity.index != 0)
            .map(|entity| (entity.index, entity.entity_rng))
            .collect::<BTreeMap<_, _>>();
        let owner_class = entities
            .iter()
            .filter(|entity| entity.active)
            .map(|entity| (entity.index, entity.class))
            .collect::<BTreeMap<_, _>>();
        let source_owner = entities
            .iter()
            .map(|entity| (entity.index, entity.source_player_entity_index()))
            .collect::<BTreeMap<_, _>>();
        let baseline_owner_max_mana = entities
            .iter()
            .filter(|entity| entity.active)
            .map(|entity| (entity.index, entity.max_mana))
            .collect::<BTreeMap<_, _>>();
        let static_spheres = static_mana_spheres_from_entities(entities, &source_owner);
        let owner_mana_rows = owner_mana_rows_from_entities(entities);
        let owner_max_mana =
            owner_max_mana_projection(&baseline_owner_max_mana, &owner_mana_rows);
        let (owner_mana_aggregate, owner_mana_global) =
            owner_mana_projection(&owner_mana_rows);
        let sentinel_rng = entities
            .iter()
            .find(|entity| entity.index == 0)
            .map_or(0, |entity| entity.entity_rng);
        let source_creature_population = entities
            .iter()
            .filter(|entity| {
                entity.active
                    && entity.class == 5
                    && entity.action != 232
                    && (entity.model < 12 || (entity.model > 15 && entity.model != 22))
            })
            .count()
            .try_into()
            .expect("source creature population fits u32");
        let raw_map_entries =
            raw_source_map_chain_entries(&terrain.planes().entity_indices, |source_entity_index| {
                entities
                    .get(usize::from(source_entity_index))
                    .map(EntitySnapshot::old_map_entity)
            })
            .map_err(NativeWorldError::new)?;
        let map_seeds = raw_map_entries
            .iter()
            .map(|entry| {
                let entity = &entities[usize::from(entry.entity_index)];
                RenderableMapSeed {
                    entity_index: entry.entity_index,
                    active: entity.active,
                    x: entity.position.x,
                    y: entity.position.y,
                }
            })
            .collect::<Vec<_>>();
        let map_chains = RenderableMapChains::from_raw_reset(
            &map_seeds,
            &terrain.planes().entity_indices,
            |source_entity_index| {
                entities
                    .get(usize::from(source_entity_index))
                    .map(EntitySnapshot::old_map_entity)
            },
            |source_entity_index| {
                entities
                    .get(usize::from(source_entity_index))
                    .map(EntitySnapshot::next_entity)
            },
        )
        .map_err(NativeWorldError::new)?;
        let (player_spell_holder_action, player_spell_holder_max_action) =
            if let Some(holder_index) = (player_spell_slot_2 != 0).then_some(player_spell_slot_2) {
                entities
                    .get(usize::from(holder_index))
                    .map_or((0, 0), |holder| {
                        (holder.source_word_2e(), holder.source_word_30())
                    })
            } else {
                (0, 0)
            };
        let mut state = Self {
            debug_damage_owner: None,
            slots: crate::slot_arena::SlotArena {
                free_slots,
                slot_generations: BTreeMap::new(),
                values: slot_rng,
            },

            replacement_cursor_exclusions: BTreeSet::new(),

            replacement_list_epoch: 0,

            global_rng,

            sentinel_rng,

            source_rng: BTreeMap::new(),

            source_phase_sidecars: BTreeMap::new(),

            source_owner,

            converted_skeleton_origins: BTreeMap::new(),

            authored_house_record_by_source: BTreeMap::new(),

            owner_class,
            owner_max_mana,
            owner_base_max_mana: baseline_owner_max_mana,

            owner_mana_rows,

            owner_mana_aggregate,

            owner_mana_global,

            spheres: static_spheres,

            death_bursts: Vec::new(),

            player_death_markers: Vec::new(),

            spell_replacements: Vec::new(),

            spell_pickups: Vec::new(),

            speed_trails: Vec::new(),

            terrain_strip_close_triggers: Vec::new(),

            authored_model45: Vec::new(),

            authored_model1: Vec::new(),

            authored_model13: Vec::new(),

            bee_creatures: Vec::new(),

            bee_model2_constructor_phase: counters[2],

            authored_bee_kill_census: BTreeMap::new(),

            source_creature_population,
            deferred_bee_reclaims: BTreeSet::new(),

            authored_switch_producers: Vec::new(),
            archer_player_feedback: BTreeMap::new(),

            authored_trees: Vec::new(),

            authored_model32: Vec::new(),

            authored_model59: Vec::new(),

            model59_smoke_children: Vec::new(),

            authored_model53: Vec::new(),

            authored_model5_water_splashes: Vec::new(),

            model13_spawned_children: Vec::new(),

            authored_model6: Vec::new(),

            model6_spawned_children: Vec::new(),

            authored_model17: Vec::new(),

            model17_spawned_children: Vec::new(),

            fields: crate::world::fields::State::default(),

            authored_model76: Vec::new(),

            model76_children: Vec::new(),

            model76_tail_spawns: Vec::new(),

            authored_class14: Vec::new(),

            authored_class5: Vec::new(),

            authored_class5_runtime: Vec::new(),
            authored_goat_targets: BTreeMap::new(),

            authored_fireflies: Vec::new(),

            authored_dragons: Vec::new(),

            authored_dragon_parts: Vec::new(),

            authored_class5_model3: Vec::new(),

            authored_class5_model3_children: Vec::new(),

            authored_class5_archer: Vec::new(),

            authored_class5_archer_children: Vec::new(),

            house_residents: creatures::settlements::SettlementPopulation::new(
                counters[12],
                counters[13],
            ),

            class5_model0_constructor_phase: counters[0],

            class5_model1_constructor_phase: counters[1],

            class5_model3_constructor_phase: counters[3],

            class5_model9_constructor_phase: counters[9],

            class5_model14_constructor_phase: counters[14],

            class5_model4_constructor_phase: counters[4],

            class5_model19_constructor_phase: counters[19],

            morph: creatures::morph::State {
                phases: [counters[16], counters[25]],
                bodies: Default::default(),
            },

            castle_auxiliary_constructor_phase: counters[15],

            class14_model3_handle: 0,
            class14_model4_handle: 0,
            activation_settings: countdown_switch::ActivationSettings::default(),

            beyond_sight_effects: Vec::new(),

            mana_attraction_fields: Vec::new(),

            possession_projectiles: Vec::new(),

            possession_guidance_source_slots: Vec::new(),

            possession_guidance_stale_records: BTreeMap::new(),

            possession_effects: Vec::new(),
            fireball_projectiles: Vec::new(),

            carriers: Vec::new(),

            castle_projectiles: Vec::new(),

            castle: Vec::new(),
            castle_links: BTreeMap::new(),
            local_player_entity_index: 0,

            castle_children: Vec::new(),
            castle_defense: castle_defense::State::default(),
            castle_defenders: Vec::new(),

            castle_footprint: None,

            castle_stage_footprints,
            historical_castle_economy: false,
            historical_collector_cave_speed: false,

            map_chains,

            player_mana,

            player_castle_entity_index: 0,

            player_castle_stage: 0,

            player_castle_aux_flags: 0,

            player_model,

            player_terrain_flags,

            player_spell_slot_2,

            player_spell_holder_action,

            player_spell_holder_max_action,

            castle_stage_coefficients: [256; 8],
            castle_owner_stage_coefficients: BTreeMap::new(),

            castle_controller_coefficients: [1; 8],
            castle_owner_controller_coefficients: BTreeMap::new(),
            events: Vec::new(),
        };
        // The imported owner rows and typed static sphere projection use the
        // same source slot. Rebuild once after construction so the
        // install/replacement semantics remain explicit if a future profile
        // includes a source-linked model-39 row outside the baseline filter.
        state.refresh_owner_mana_rows();
        state.publish_owner_mana_projection();
        Ok(state)
    }

    pub(crate) fn for_each_live_replaceable_arena_row(
        &self,
        mut visit: impl FnMut(u16, ArenaObjectKind),
    ) {
        for child in self
            .castle_defenders
            .iter()
            .filter(|child| child.active && child.control_flags & SOURCE_REPLACEABLE_FLAG != 0)
        {
            visit(
                child.source_entity_index,
                ArenaObjectKind::CastleAuxiliary,
            );
        }

        macro_rules! visit_flagged_rows {
            ($rows:expr, $kind:ident) => {
                for row in $rows
                    .iter()
                    .filter(|row| row.active && row.control_flags & SOURCE_REPLACEABLE_FLAG != 0)
                {
                    visit(row.source_entity_index, ArenaObjectKind::$kind);
                }
            };
        }

        // These are the explicitly modeled economy-arena carriers whose
        // stored control dword carries byte[2] & 2. This owner-local scan does
        // not claim authority over Level 2 rows outside this economy arena.
        visit_flagged_rows!(self.spheres, ManaSphere);
        visit_flagged_rows!(self.authored_trees, AuthoredTree);
        visit_flagged_rows!(self.fireball_projectiles, FireballProjectile);
        visit_flagged_rows!(self.castle_projectiles, CastleProjectile);
        visit_flagged_rows!(self.death_bursts, DeathBurst);
        visit_flagged_rows!(self.authored_model1, AuthoredModel1);
        visit_flagged_rows!(self.model59_smoke_children, Model59SmokeChild);
        visit_flagged_rows!(
            self.authored_model5_water_splashes,
            AuthoredModel5WaterSplash
        );
        visit_flagged_rows!(self.authored_model13, AuthoredModel13);
        visit_flagged_rows!(self.authored_model6, AuthoredModel6);
        visit_flagged_rows!(self.model13_spawned_children, Model13SpawnedChild);
        visit_flagged_rows!(self.model17_spawned_children, Model17SpawnedChild);
        visit_flagged_rows!(self.model76_tail_spawns, Model76TailSpawn);
    }

    pub(crate) fn allocate_slot(&mut self) -> Option<u16> {
        if let Some(slot) = self.slots.pop_free() {
            self.fields.skeleton_summon.forget(slot);
            self.converted_skeleton_origins.remove(&slot);
            // `NewEvent` overwrites the fixed source record at this slot.
            self.possession_guidance_stale_records.remove(&slot);
            self.source_phase_sidecars.remove(&slot);
            self.source_owner.remove(&slot);
            self.slots.advance_generation(slot);
            return Some(slot);
        }

        // `NewEvent_4A050` falls through to the lowest live replaceable row
        // when `sub_49F90` has no ordinary free slot. Evict the typed
        // projection directly; `release_slot` would incorrectly add this row
        // to the ordinary free stack and would lose the source relation that
        // `sub_5FF50` cleans for Castle auxiliaries.
        let mut candidate = None;
        self.for_each_live_replaceable_arena_row(|slot, kind| {
            if !self.replacement_cursor_exclusions.contains(&slot)
                && candidate.map_or(true, |(current, _)| slot < current)
            {
                candidate = Some((slot, kind));
            }
        });
        let (slot, kind) = candidate?;
        self.replace_typed_source_slot(slot, kind)
    }

    /// NewEvent's frozen pointer identifies the address to overwrite. The
    /// current row's replaceable bit need not still match the rebuild scan.
    pub(crate) fn replace_typed_source_slot(
        &mut self,
        slot: u16,
        kind: ArenaObjectKind,
    ) -> Option<u16> {
        self.possession_guidance_stale_records.remove(&slot);
        self.source_phase_sidecars.remove(&slot);

        macro_rules! remove_flagged_row {
            ($rows:expr) => {{
                let Some(index) = $rows.iter().position(|row| row.source_entity_index == slot)
                else {
                    return None;
                };
                $rows.remove(index);
            }};
        }

        match kind {
            ArenaObjectKind::CastleAuxiliary => {
                let Some(index) = self
                    .castle_defenders
                    .iter()
                    .position(|child| child.source_entity_index == slot)
                else {
                    return None;
                };
                self.castle_defenders.remove(index);
            }
            ArenaObjectKind::ManaSphere => remove_flagged_row!(self.spheres),
            ArenaObjectKind::AuthoredTree => remove_flagged_row!(self.authored_trees),
            ArenaObjectKind::FireballProjectile => {
                remove_flagged_row!(self.fireball_projectiles);
            }
            ArenaObjectKind::CastleProjectile => {
                remove_flagged_row!(self.castle_projectiles);
            }
            ArenaObjectKind::PossessionProjectile => {
                remove_flagged_row!(self.possession_projectiles);
            }
            ArenaObjectKind::PossessionEffect => {
                remove_flagged_row!(self.possession_effects);
            }
            ArenaObjectKind::DeathBurst => remove_flagged_row!(self.death_bursts),
            ArenaObjectKind::AuthoredModel1 => remove_flagged_row!(self.authored_model1),
            ArenaObjectKind::Model59SmokeChild => {
                remove_flagged_row!(self.model59_smoke_children);
            }
            ArenaObjectKind::AuthoredModel5WaterSplash => {
                remove_flagged_row!(self.authored_model5_water_splashes);
            }
            ArenaObjectKind::AuthoredModel13 => {
                remove_flagged_row!(self.authored_model13);
            }
            ArenaObjectKind::AuthoredModel6 => remove_flagged_row!(self.authored_model6),
            ArenaObjectKind::Model13SpawnedChild => {
                remove_flagged_row!(self.model13_spawned_children);
            }
            ArenaObjectKind::Model17SpawnedChild => {
                remove_flagged_row!(self.model17_spawned_children);
            }
            ArenaObjectKind::Model76TailSpawn => {
                remove_flagged_row!(self.model76_tail_spawns);
            }
            _ => return None,
        }
        let _ = self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: slot,
            active: false,
            x: 0,
            y: 0,
        });
        self.slots.values.remove(&slot);
        self.source_rng.remove(&slot);
        self.source_owner.remove(&slot);
        self.fields.skeleton_summon.forget(slot);
        self.castle_defense.forget(slot);
        self.slots.advance_generation(slot);
        // The fallback branch zeroes every rebuilt model/class list head.
        // A later callback in this same UpdateEntities walk must therefore
        // observe empty membership even when its individual handles did not
        // change generation.
        self.replacement_list_epoch = self.replacement_list_epoch.wrapping_add(1);
        Some(slot)
    }

    /// SourceArena combines this typed candidate with its authoritative raw
    /// records. No raw control flags are copied into this carrier.
    pub(crate) fn typed_replacement_candidate(&self) -> Option<u16> {
        let mut candidate = None;
        self.for_each_live_replaceable_arena_row(|slot, _| {
            if self.raw_replacement_candidate_allowed(slot)
                && candidate.is_none_or(|current| slot < current)
            {
                candidate = Some(slot);
            }
        });
        candidate
    }

    pub(crate) fn raw_replacement_candidate_allowed(&self, slot: u16) -> bool {
        !self.replacement_cursor_exclusions.contains(&slot)
    }

    /// Fallback NewEvent metadata, after SourceArena retires the raw row.
    /// It never appends to the ordinary free stack.
    pub(crate) fn claim_raw_replacement_slot(&mut self, slot: u16) -> u16 {
        self.fields.skeleton_summon.forget(slot);
        self.converted_skeleton_origins.remove(&slot);
        self.possession_guidance_stale_records.remove(&slot);
        self.source_phase_sidecars.remove(&slot);
        self.source_owner.remove(&slot);
        self.map_chains.set_map_entity_unlink(slot);
        self.slots.values.remove(&slot);
        self.source_rng.remove(&slot);
        self.slots.advance_generation(slot);
        self.replacement_list_epoch = self.replacement_list_epoch.wrapping_add(1);
        slot
    }

    #[must_use]
    pub(crate) fn source_list_epoch(&self) -> u32 {
        self.replacement_list_epoch
    }

    pub(crate) fn new_event_rng(&self, source_slot: u16) -> u16 {
        // Pinned remc2 NewEvent_4A050: rand_0x14 is the source slot plus the
        // global D41A0.rand_0x8 stream, not the inactive row's stale RNG.
        source_slot.wrapping_add(self.global_rng as u16)
    }

    /// Advance the source-global `D41A0.rand_0x8` stream once for each
    /// `ApplyEvents_498A0` invocation. The source keeps this as a full
    /// 32-bit value; NewEvent consumes its low word only after adding the
    /// allocated source slot. Keeping the full stream is required so the
    /// next source pass does not silently repeat after a high-word carry.
    pub(crate) fn advance_global_rng(&mut self) {
        self.global_rng = next_rng32(self.global_rng);
    }

    pub(crate) fn release_slot(&mut self, slot: u16, entity_rng: Option<u16>) {
        if slot == 0 {
            return;
        }
        self.fields.skeleton_summon.forget(slot);
        self.authored_goat_targets.remove(&slot);
        self.castle_defense.forget(slot);
        self.converted_skeleton_origins.remove(&slot);
        let _ = self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: slot,
            active: false,
            x: 0,
            y: 0,
        });
        if self.slots.free_slots.contains(&slot) {
            return;
        }
        if let Some(entity_rng) = entity_rng {
            self.slots.values.insert(slot, entity_rng);
        }
        // `sub_57F20` appends reclaimed rows to the live LIFO stack. Do not
        // rebuild/sort here: the highest numeric row reclaimed later in the
        // ascending cleanup scan must be the next `NewEvent` allocation even
        // when older reset-free rows remain below it. `rebuild_free_arena`
        // owns the separate source-wide descending reconstruction.
        self.slots.push_free(slot);
    }

    /// Rebuild the source free-arena sidecars using the validated reset pool
    /// and the currently live typed rows.  This is the bounded equivalent of
    /// `sub_49F90`: reclaim rows already marked inactive, then retry the
    /// allocator from descending source-slot order without inventing a new
    /// pool or changing any live relation.
    pub(crate) fn rebuild_free_arena(&mut self, reset_free_slots: &[u16]) {
        self.replacement_cursor_exclusions.clear();
        // sub_49F90 scans class-zero slots; it does not run sub_57F20 on
        // switches hidden earlier in this same source pass.
        self.reclaim_inactive_slots_with_policy(true, false);
        let occupied = self
            .live_arena_cursor_rows()
            .into_iter()
            .map(|row| row.source_slot)
            // Possession callbacks disable their row in the landing pass but
            // source `UpdateEntities_57730` does not free it until the next
            // pass prologue. It is inactive (and therefore absent from the
            // live cursor) yet must remain unavailable to `NewEvent`.
            .chain(
                self.possession_projectiles
                    .iter()
                    .filter(|projectile| !projectile.active)
                    .map(|projectile| projectile.source_entity_index),
            )
            .chain(
                self.possession_effects
                    .iter()
                    .filter(|effect| !effect.active)
                    .map(|effect| effect.source_entity_index),
            )
            .chain(
                self.fireball_projectiles
                    .iter()
                    .filter(|projectile| !projectile.active && projectile.drawing_disabled)
                    .map(|projectile| projectile.source_entity_index),
            )
            .chain(
                self.castle_projectiles
                    .iter()
                    .filter(|projectile| !projectile.active && projectile.drawing_disabled)
                    .map(|projectile| projectile.source_entity_index),
            )
            .chain(
                self.death_bursts
                    .iter()
                    .filter(|burst| !burst.active)
                    .map(|burst| burst.source_entity_index),
            )
            .chain(self.authored_house_record_by_source.keys().copied())
            .chain(
                self.authored_switch_producers
                    .iter()
                    .map(|source| source.source_entity_index),
            )
            .chain(
                self.authored_model32
                    .iter()
                    .map(|source| source.source_entity_index),
            )
            .collect::<BTreeSet<_>>();
        // The source scans current class-zero rows. `free_slots` is the
        // canonical Rust projection of that live set, including slots freed
        // since reset; the reset pool remains a compatibility input for rows
        // that have never been allocated in this bounded carrier.
        let currently_free = self.slots.free_slots.iter().copied().collect::<BTreeSet<_>>();
        self.slots.free_slots = reset_free_slots
            .iter()
            .chain(self.slots.free_slots.iter())
            .copied()
            .filter(|slot| {
                !occupied.contains(slot)
                    && (currently_free.contains(slot) || !self.slots.slot_generations.contains_key(slot))
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.slots.free_slots
            .sort_unstable_by(|left, right| right.cmp(left));
    }

    /// Apply the unconditional `dword_0x11e6--` at the end of remc2's player
    /// death contact. The skipped slot stays unavailable until sub_49F90
    /// rebuilds the candidate array.
    pub(in crate::native_world) fn decrement_replacement_cursor_after_player_contact(&mut self) {
        let mut candidate = None;
        self.for_each_live_replaceable_arena_row(|slot, _| {
            if !self.replacement_cursor_exclusions.contains(&slot)
                && candidate.is_none_or(|current| slot < current)
            {
                candidate = Some(slot);
            }
        });
        if let Some(slot) = candidate {
            self.replacement_cursor_exclusions.insert(slot);
        }
    }
}
