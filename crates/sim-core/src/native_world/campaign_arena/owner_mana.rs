//! Owner mana and Castle coefficients.
use crate::native_world::*;

impl WorldObjectState {
    /// Override the imported owner capacity used by the source's
    /// `sub_36D50` merge arbitration when two non-neutral owners collide.
    pub fn set_owner_max_mana(&mut self, owner_entity_index: u16, max_mana: i32) {
        self.owner_max_mana.insert(owner_entity_index, max_mana);
    }

    /// Refresh the current class/model-filtered source rows after a typed
    /// economy mutation. Baseline rows retain the last source-boundary
    /// relation; the owning pass below is the only place that adopts newly
    /// written `source_owner` relations. The published aggregate and global
    /// counter remain frozen until that boundary as they do in `sub_60F00`.
    pub(crate) fn refresh_owner_mana_rows(&mut self) {
        let imported_source_slots = self
            .owner_mana_rows
            .iter()
            .filter(|row| !self.slots.slot_generations.contains_key(&row.source_entity_index))
            .map(|row| row.source_entity_index)
            .collect::<BTreeSet<_>>();
        let mut active_dynamic_source_slots = BTreeSet::new();
        for castle in self.live_castles() {
            active_dynamic_source_slots.insert(castle.source_entity_index);
        }
        active_dynamic_source_slots.extend(
            self.castle_children
                .iter()
                .filter(|child| child.active)
                .map(|child| child.source_entity_index),
        );
        active_dynamic_source_slots.extend(
            self.castle_defenders
                .iter()
                .filter(|row| row.active)
                .map(|row| row.source_entity_index),
        );
        active_dynamic_source_slots.extend(
            self.spheres
                .iter()
                .filter(|sphere| sphere.active)
                .map(|sphere| sphere.source_entity_index),
        );
        active_dynamic_source_slots.extend(
            self.carriers
                .iter()
                .filter(|carrier| carrier.active)
                .map(|carrier| carrier.source_entity_index),
        );
        // Retain settlement rows frozen at the source boundary only while
        // their owning family still holds that exact slot generation.
        active_dynamic_source_slots.extend(self.settlement_mana_source_slots().filter(|slot| {
            self.source_owner.contains_key(slot) && !self.slots.free_slots.contains(slot)
        }));
        self.owner_mana_rows.retain(|row| {
            imported_source_slots.contains(&row.source_entity_index)
                || active_dynamic_source_slots.contains(&row.source_entity_index)
        });
        let castles = self.live_castles().copied().collect::<Vec<_>>();
        for castle in castles {
            self.install_owner_mana_row(
                castle.source_entity_index,
                castle.source_class,
                castle.source_model,
                castle.player_entity_index,
                castle.mana,
            );
        }
        let children = self
            .castle_children
            .iter()
            .filter(|child| child.active)
            .copied()
            .collect::<Vec<_>>();
        for child in children {
            self.install_owner_mana_row(
                child.source_entity_index,
                child.source_class,
                child.model,
                child.player_entity_index,
                child.mana,
            );
        }
        let defenders = self
            .castle_defenders
            .iter()
            .filter(|row| row.active)
            .copied()
            .collect::<Vec<_>>();
        for actor in defenders {
            self.install_owner_mana_row(
                actor.source_entity_index,
                5,
                15,
                actor.player_entity_index,
                actor.mana,
            );
        }
        let spheres = self
            .spheres
            .iter()
            .filter(|sphere| sphere.active)
            .copied()
            .collect::<Vec<_>>();
        for sphere in spheres {
            self.install_owner_mana_row(
                sphere.source_entity_index,
                10,
                39,
                sphere.player_entity_index,
                sphere.mana,
            );
        }
        let carriers = self
            .carriers
            .iter()
            .filter(|carrier| carrier.active)
            .copied()
            .collect::<Vec<_>>();
        for carrier in carriers {
            self.install_owner_mana_row(
                carrier.source_entity_index,
                3,
                3,
                carrier.owner_entity_index,
                carrier.carried_mana,
            );
        }
        self.owner_mana_rows
            .sort_unstable_by_key(|row| row.source_entity_index);
    }

    pub(in crate::native_world) fn publish_owner_mana_projection(&mut self) {
        let (aggregate, global) = owner_mana_projection(&self.owner_mana_rows);
        self.owner_mana_aggregate = aggregate;
        self.owner_mana_global = global;
        #[cfg(test)]
        OWNER_MANA_PUBLICATIONS.with(|trace| {
            if let Some(receipts) = trace.borrow_mut().as_mut() {
                receipts.push((global, self.owner_mana_rows.clone()));
            }
        });
    }

    #[cfg(test)]
    pub(crate) fn start_owner_mana_projection_trace() {
        OWNER_MANA_PUBLICATIONS.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
    }

    #[cfg(test)]
    pub(crate) fn take_owner_mana_projection_trace() -> Vec<(i32, Vec<OwnerManaRow>)> {
        OWNER_MANA_PUBLICATIONS.with(|trace| trace.borrow_mut().take().unwrap_or_default())
    }

    /// Run the source `sub_60F00` owner-row reset at the owning-pass
    /// boundary. Raw creatures born during the previous cursor must enter
    /// the same scan as imported records and typed economy rows. The caller
    /// supplies the current arena, after hidden-row reclaim; typed slots
    /// exclude their stale raw shadows. Later callbacks cannot republish the
    /// resulting global or capacity sinks before the next source boundary.
    pub(in crate::native_world) fn rebuild_owner_mana_projection_at_source_boundary(
        &mut self,
        current_raw_rows: &[EntitySnapshot],
    ) {
        let typed_slots = self
            .live_arena_slots()
            .into_iter()
            .collect::<BTreeMap<_, _>>();
        self.owner_mana_rows.clear();
        self.refresh_owner_mana_rows();
        // These actors have retired their raw shadows. Read their current
        // carriers, including body mana copied by the source constructors;
        // neither reset packets nor a caster/parent relation owns this mana.
        let typed_mana_rows = self
            .authored_class5
            .iter()
            .filter(|row| {
                row.active
                    && typed_slots.get(&row.source_entity_index)
                        == Some(&ArenaObjectKind::AuthoredClass5)
            })
            .map(|row| {
                (
                    row.source_entity_index,
                    5,
                    row.model,
                    self.source_owner(row.source_entity_index),
                    row.mana,
                )
            })
            .chain(
                self.bee_creatures
                    .iter()
                    .filter(|row| {
                        row.active
                            && typed_slots.get(&row.source_entity_index)
                                == Some(&ArenaObjectKind::BeeCreature)
                    })
                    .map(|row| {
                        (
                            row.source_entity_index,
                            row.source_class,
                            row.model,
                            self.source_owner(row.source_entity_index),
                            row.mana,
                        )
                    }),
            )
            .chain(
                self.authored_dragon_parts
                    .iter()
                    .filter(|row| {
                        row.active
                            && typed_slots.get(&row.source_entity_index)
                                == Some(&ArenaObjectKind::AuthoredDragonPart)
                    })
                    .map(|row| {
                        (
                            row.source_entity_index,
                            5,
                            row.model,
                            self.source_owner(row.source_entity_index),
                            row.mana,
                        )
                    }),
            )
            .chain(
                self.authored_class5_model3_children
                    .iter()
                    .filter(|row| {
                        row.active
                            && typed_slots.get(&row.source_entity_index)
                                == Some(&ArenaObjectKind::AuthoredClass5Model3Child)
                    })
                    .map(|row| {
                        (
                            row.source_entity_index,
                            5,
                            row.model,
                            row.player_owner_entity_index,
                            row.mana,
                        )
                    }),
            )
            .chain(
                self.authored_model45
                    .iter()
                    .filter(|row| {
                        row.active
                            && typed_slots.get(&row.source_entity_index)
                                == Some(&ArenaObjectKind::AuthoredModel45)
                    })
                    .map(|row| {
                        (
                            row.source_entity_index,
                            row.source_class,
                            row.model,
                            self.source_owner(row.source_entity_index),
                            row.mana,
                        )
                    }),
            )
            .collect::<Vec<_>>();
        for (slot, class, model, owner, mana) in typed_mana_rows {
            self.install_owner_mana_row(slot, class, model, owner, mana);
        }
        // Install raw rows after the typed refresh: a dynamically allocated
        // raw creature has a slot generation, but no typed-family carrier.
        // Re-reading the current arena at every boundary also removes rows
        // reclaimed or replaced since the preceding scan.
        for source in current_raw_rows.iter().filter(|source| {
            source.active
                && !typed_slots.contains_key(&source.index)
                && !self.slots.free_slots.contains(&source.index)
                && owner_mana_row_qualifies(source.class, source.model)
        }) {
            self.owner_mana_rows.push(OwnerManaRow {
                source_entity_index: source.index,
                source_class: source.class,
                source_model: source.model,
                player_entity_index: source.source_player_entity_index(),
                mana: source.mana,
                active: true,
            });
        }
        self.owner_mana_rows
            .sort_unstable_by_key(|row| row.source_entity_index);
        self.publish_owner_mana_projection();
    }

    /// Run the source `sub_60F00` max-mana reset/sink at its owning-pass
    /// boundary. Generic sphere/carrier mutations refresh the underlying rows
    /// but must not publish aggregate/global/capacity earlier than this turn.
    pub(in crate::native_world) fn rebuild_owner_max_mana_projection(
        &mut self,
        reset_owner_max_mana: &BTreeMap<u16, i32>,
    ) {
        self.owner_max_mana =
            owner_max_mana_projection(reset_owner_max_mana, &self.owner_mana_rows);
    }

    /// Ordinary MC2 AddPlayer5C950 initializes maxMana1000, then copies it
    /// to A4[0x150] before the first60F00 census. Captured entity maxMana
    /// may already include owned rows and cannot serve as this reset value.
    /// Generic from_parts inputs retain their explicit bases unless this
    /// source adapter binds an actual wizard from the owner player roster.
    pub(crate) fn bind_source_wizard_mana_bases(
        &mut self,
        players: &[PlayerSnapshot],
        entities: &[EntitySnapshot],
    ) {
        for player in players {
            if entities.get(usize::from(player.entity_index)).is_some_and(|actor| {
                actor.active && actor.index == player.entity_index
                    && actor.class == 3 && matches!(actor.model, 0 | 1)
            }) {
                self.bind_wizard_mana_base(player.entity_index,
                    crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES.revival_max_mana);
            }
        }
        self.rebuild_source_owner_max_mana_projection();
    }

    pub(crate) fn bind_wizard_mana_base(&mut self, player: u16, mana: i32) {
        self.owner_base_max_mana.insert(player, mana);
    }

    pub(crate) fn rebuild_source_owner_max_mana_projection(&mut self) {
        self.owner_max_mana = owner_max_mana_projection(
            &self.owner_base_max_mana, &self.owner_mana_rows,
        );
    }

    #[must_use]
    pub fn owner_mana_aggregate(&self, owner_entity_index: u16) -> i32 {
        self.owner_mana_aggregate
            .get(&owner_entity_index)
            .copied()
            .unwrap_or_default()
    }

    #[must_use]
    pub const fn owner_mana_global(&self) -> i32 {
        self.owner_mana_global
    }

    /// Capacity frozen by the most recent source `sub_60F00` scan and used
    /// by the ordinary sphere-ownership arbitration consumer.
    #[must_use]
    pub fn owner_max_mana_capacity(&self, owner_entity_index: u16) -> i32 {
        self.owner_max_mana
            .get(&owner_entity_index)
            .copied()
            .unwrap_or_default()
    }

    /// Bind one imported `sub_60810` life coefficient. `256` is the source
    /// identity coefficient; callers with the preserved nested player-state
    /// bytes can provide the exact value for each stage.
    pub fn set_castle_stage_coefficient(&mut self, level: u8, coefficient: u16) -> bool {
        let Some(value) = self.castle_stage_coefficients.get_mut(usize::from(level)) else {
            return false;
        };
        *value = coefficient;
        true
    }

    pub(crate) fn set_castle_stage_coefficient_for_owner(
        &mut self,
        owner: u16,
        level: u8,
        coefficient: u16,
    ) -> bool {
        if owner == 0 || usize::from(level) >= self.castle_stage_coefficients.len() {
            return false;
        }
        let key = (owner, self.slot_generation(owner));
        self.castle_owner_stage_coefficients
            .entry(key)
            .or_insert(self.castle_stage_coefficients)[usize::from(level)] = coefficient;
        true
    }

    pub(in crate::native_world) fn castle_stage_coefficient_for_owner(&self, owner: u16, level: u8) -> u16 {
        self.castle_owner_stage_coefficients
            .get(&(owner, self.slot_generation(owner)))
            .unwrap_or(&self.castle_stage_coefficients)
            .get(usize::from(level))
            .copied()
            .unwrap_or(256)
    }

    /// Bind the raw player `array_0x24E[9 + level]` byte copied to each
    /// model-79 controller by source `sub_613D0`.
    pub fn set_castle_controller_coefficient(&mut self, level: u8, coefficient: u8) -> bool {
        let Some(value) = self
            .castle_controller_coefficients
            .get_mut(usize::from(level))
        else {
            return false;
        };
        *value = coefficient;
        true
    }

    pub(crate) fn set_castle_controller_coefficient_for_owner(
        &mut self,
        owner: u16,
        level: u8,
        coefficient: u8,
    ) -> bool {
        if owner == 0 || usize::from(level) >= self.castle_controller_coefficients.len() {
            return false;
        }
        let key = (owner, self.slot_generation(owner));
        self.castle_owner_controller_coefficients
            .entry(key)
            .or_insert(self.castle_controller_coefficients)[usize::from(level)] = coefficient;
        true
    }

    pub(in crate::native_world) fn castle_controller_coefficients_for_owner(&self, owner: u16) -> &[u8; 8] {
        self.castle_owner_controller_coefficients
            .get(&(owner, self.slot_generation(owner)))
            .unwrap_or(&self.castle_controller_coefficients)
    }

    /// Bind a defender's source `byte_0x3E_62` cadence phase. The source
    /// stores this byte on the child entity, independently of Castle phase;
    /// callers without an imported byte use the Castle phase at allocation.
    pub fn set_castle_defender_source_phase(&mut self, slot: u16, phase: u8) -> bool {
        let Some(child) = self.castle_children.iter_mut().find(|child| {
            child.active
                && child.source_entity_index == slot
                && child.model == 3
                && child.action == 9
        }) else {
            return false;
        };
        child.source_byte_3e = phase;
        true
    }

    /// Rebuild `UpdateEntities_57730`'s model-39 guidance membership once at
    /// the source-pass boundary. Same-pass births are deliberately absent;
    /// callbacks resolve these fixed slots against the current record.
    pub(in crate::native_world) fn rebuild_possession_guidance_source_slots(&mut self) {
        self.possession_guidance_source_slots = self
            .spheres
            .iter()
            .filter(|sphere| sphere.active || sphere.pending_delete)
            .map(|sphere| sphere.source_entity_index)
            .collect();
        self.possession_guidance_source_slots.sort_unstable();
        self.possession_guidance_source_slots.dedup();
    }
}
