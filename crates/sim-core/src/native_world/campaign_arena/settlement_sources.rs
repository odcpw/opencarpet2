//! Settlement and early effect source visits.
use crate::native_world::*;

impl WorldObjectState {
    /// Allocate the authored class-10/model-13 emitter initialized by the
    /// pinned `sub_4EF90` constructor.  The authored trigger is owned by the
    /// Level 2 activation route; this method owns source-pool allocation,
    /// map linkage, and the exact constructor payload.
    pub fn allocate_authored_model13(
        &mut self,
        authored_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel13Source> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let mut position = position;
        position.z = terrain.ground_height(position);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        // sub_4EF90 clears bits 3 and 17, sets byte 2 bit 1, then sets the
        // drawing bit in byte 0 before copying max-life to life.
        let source = AuthoredModel13Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng,
            authored_index,
            source_class: 10,
            model: 19,
            action: 19,
            subspell_index: 200,
            max_life: 240,
            life: 240,
            dword_0x10: 0,
            particle_index: 228,
            control_flags: 0x0002_0001,
            shift_rot_x: 512,
            shift_rot_y: 512,
            position,
            phase: source_entity_index as u8,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model13.push(source);
        Some(source)
    }

    /// Allocate the authored class-10/model-6 event initialized by
    /// `NewAdd0A06_4E5F0`. The constructor's fixed payload is source-backed:
    /// action/model 6, subspell 50, max/life 240, particle 228, clear low
    /// control byte, set byte-2 bit 1, shifts 272/1536, and height offset 0.
    pub fn allocate_authored_model6(
        &mut self,
        authored_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel6Source> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_authored_model6(source_entity_index, authored_index, position, terrain)
    }

    /// NewAdd0A06 after the source arena assigned its fixed address.
    pub(crate) fn initialize_authored_model6(
        &mut self,
        source_entity_index: u16,
        authored_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel6Source> {
        let entity_rng = self.new_event_rng(source_entity_index);
        let mut position = position;
        position.z = terrain.ground_height(position);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = AuthoredModel6Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng,
            authored_index,
            model: 6,
            action: 6,
            subspell_index: 50,
            max_life: 240,
            life: 240,
            height_offset: 0,
            dword_0x10: 0,
            particle_index: 228,
            // NewAdd0A06 clears collision bit8, sets the replaceable bit,
            // then AddEventToMap publishes source map bit4.
            control_flags: 0x0002_0004,
            shift_rot_x: 272,
            shift_rot_y: 1536,
            position,
            phase: source_entity_index as u8,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model6.push(source);
        Some(source)
    }

    /// Allocate the generic class-14/model-3 or model-5 authored event
    /// produced by `sub_4A310`.  The pinned constructor uses action 8 and
    /// particle 338 for model 3 (`sub_51570`), and action 10 and particle 280
    /// for model 5 (`sub_51610`).  No mission trigger is inferred here: the
    /// caller explicitly selects an authored row that has already fired.
    pub fn allocate_authored_class14(
        &mut self,
        authored_index: u16,
        model: u8,
        experience_award: Option<i32>,
        activation_group: i16,
        stage_tag: i16,
        position: Position,
    ) -> Option<AuthoredItemSource> {
        let constructor =
            crate::world::items::AuthoredConstructor::for_source(model, experience_award)?;
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = constructor.construct(
            source_entity_index,
            entity_rng,
            authored_index,
            activation_group,
            stage_tag,
            position,
        );
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_class14.push(source);
        if model == 3 {
            self.class14_model3_handle = source_entity_index;
        } else if model == 4 {
            self.class14_model4_handle = source_entity_index;
        }
        Some(source)
    }

    pub(in crate::native_world) fn allocate_house_resident(
        &mut self,
        parent_house_entity_index: u16,
        owner_entity_index: u16,
        request: HouseResidentRequest,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        if request.model == 4 {
            return self.allocate_house_archer(
                parent_house_entity_index,
                owner_entity_index,
                request,
                terrain,
            );
        }
        self.allocate_settlement_resident(
            parent_house_entity_index,
            owner_entity_index,
            request,
            terrain,
        )
    }

    #[must_use]
    pub fn house_residents(&self) -> &[HouseResidentSource] {
        &self.house_residents
    }

    pub(in crate::native_world) fn set_house_owner_relation(&mut self, source_slot: u16, owner_entity_index: u16) {
        self.source_owner.insert(source_slot, owner_entity_index);
    }

    /// Reserve one shared numeric row for a typed authored House. Publication
    /// of the slot, map link, RNG and private semantic identity is atomic.
    pub(in crate::native_world) fn allocate_authored_house_slot(
        &mut self,
        authored_record: u16,
        position: Position,
    ) -> Option<(u16, u16)> {
        let source_slot = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_slot);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_slot, None);
            return None;
        }
        self.source_rng.insert(source_slot, entity_rng);
        self.source_owner.insert(source_slot, 0);
        self.owner_class.insert(source_slot, HOUSE_CLASS);
        self.authored_house_record_by_source
            .insert(source_slot, authored_record);
        Some((source_slot, entity_rng))
    }

    #[must_use]
    pub(in crate::native_world) fn authored_house_record(&self, source_slot: u16) -> Option<u16> {
        self.authored_house_record_by_source
            .get(&source_slot)
            .copied()
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn authored_house_source_slot(&self, authored_record: u16) -> Option<u16> {
        self.authored_house_record_by_source
            .iter()
            .find_map(|(source_slot, record)| (*record == authored_record).then_some(*source_slot))
    }

    pub(in crate::native_world) fn rollback_authored_house_slot(&mut self, source_slot: u16) {
        self.authored_house_record_by_source.remove(&source_slot);
        self.source_owner.remove(&source_slot);
        self.owner_class.remove(&source_slot);
        self.source_rng.remove(&source_slot);
        self.release_slot(source_slot, None);
    }

    pub(in crate::native_world) fn reclaim_house_source_slot_at_source_boundary(
        &mut self,
        source_slot: u16,
        source_rng: u16,
    ) {
        self.authored_house_record_by_source.remove(&source_slot);
        self.source_owner.remove(&source_slot);
        self.owner_class.remove(&source_slot);
        self.source_rng.remove(&source_slot);
        self.release_slot(source_slot, Some(source_rng));
    }

    /// Advance one model-1 root through `AddQuickfair0A_01_30F60`.
    ///
    /// The callback's transition order is life guard, first sound latch,
    /// SEARCH.DAT shape-0 walk, then the independent ApplyEvents phase
    /// increment. A negative pre-decrement return hides the root and consumes
    /// no Quickfair draw. The three accepted shape cells use the existing
    /// model-0 child arena, which is the pinned `NewAdd0A00_4E320` producer
    /// used by `IfSubtypeCallCreatingManaSphere_4A190(10, 0)`.
    pub fn step_authored_model1_slot(&mut self, source_slot: u16) -> bool {
        let Some(mut source) = self
            .authored_model1
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)
            .copied()
        else {
            return false;
        };
        let life_before = source.life;
        source.life = source.life.wrapping_sub(1);
        if life_before < 0 {
            source.drawing_enabled = false;
        } else {
            if source.control_flags & 0x02 == 0 {
                source.control_flags |= 0x02;
                source.last_sound_id = 3;
                self.prepare_sound(source_slot, source_slot, -1, 3);
            }
            for (offset_x, offset_y) in [(0_i32, 0_i32), (1, 0), (0, 1)] {
                source.entity_rng = next_rng16(source.entity_rng);
                if source.entity_rng % 0x9d < 79 {
                    continue;
                }
                source.entity_rng = next_rng16(source.entity_rng);
                let child_x = i32::from(source.position.x) - 96
                    + 192 * offset_x
                    + i32::from(source.entity_rng % 0x81)
                    - 64;
                source.entity_rng = next_rng16(source.entity_rng);
                let child_y = i32::from(source.position.y) - 96
                    + 192 * offset_y
                    + i32::from(source.entity_rng % 0x81)
                    - 64;
                let child_position = Position {
                    x: child_x as u16,
                    y: child_y as u16,
                    z: source.position.z,
                };
                let _ = self.allocate_model0_child(
                    source_slot,
                    source_slot,
                    0,
                    child_position,
                    // NewAdd0A00 starts at 0x0002_0000; Quickfair's
                    // producer then applies the source's 0x80 child bit.
                    0x0002_0080,
                    128,
                    128,
                );
            }
        }
        source.phase = source.phase.wrapping_add(1);
        // NewEvent may replace an earlier temporary carrier and compact this
        // vector. Resolve the surviving source by its numeric slot again.
        let Some(current) = self
            .authored_model1
            .iter_mut()
            .find(|current| current.active && current.source_entity_index == source_slot)
        else {
            return false;
        };
        *current = source;
        self.source_rng.insert(source_slot, source.entity_rng);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    pub fn step_spell_pickup_slot(&mut self, source_slot: u16) -> bool {
        let Some(source) = self
            .spell_pickups
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        source.phase = source.phase.wrapping_add(1);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    /// Keep the shared class-15 entity projection and the source-arena cursor
    /// on the same live row after `sub_68FF0` changes an ordinary pickup into
    /// its active holder. The scheduler resolves the next visit from this
    /// arena selector, so retaining the pre-acquisition action would dispatch
    /// a stale callback even though the entity record already says otherwise.
    pub(in crate::native_world) fn sync_spell_pickup_projection(
        &mut self,
        source_slot: u16,
        action: u8,
        position: Position,
    ) -> bool {
        let Some(source) = self
            .spell_pickups
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        source.action = action;
        source.position = position;
        true
    }

    /// A source callback set byte1 mask0x04 (dword0x400).
    /// Keep the raw hidden row through this pass; the existing next-prologue
    /// cleanup owns unlink, RNG retention and release of its numeric slot.
    pub(in crate::native_world) fn retire_hidden_spell_source(&mut self, source_slot: u16) {
        if let Some(source) = self
            .spell_pickups
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
        {
            source.active = false;
        }
        if let Some(source) = self
            .spell_replacements
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot)
        {
            source.active = false;
        }
    }

    pub fn step_authored_model45_slot(&mut self, source_slot: u16) -> bool {
        let Some(source) = self
            .authored_model45
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };

        // `sub_3A650` is class-10/model-45/action-51's callback.  The
        // constructor leaves `word_0x96_150` at zero for these authored rows,
        // so its source scan has no parent target; it only sets the hidden
        // drawing bit. This production route is UpdateEntities: the outer
        // scheduler increments byte 0x3E after callback return, and only the
        // following pass prologue unlinks and returns the row to NewEvent.
        if source.action == 51 {
            source.drawing_enabled = false;
            return true;
        }
        false
    }

    /// Reclaim model-45 rows hidden by the preceding UpdateEntities callback.
    /// `sub_3A650` only disables drawing; `sub_57F20` owns unlink/release at
    /// the next UpdateEntities prologue.
    pub(in crate::native_world) fn reclaim_hidden_authored_model45_rows_at_source_boundary(&mut self) {
        let hidden = self
            .authored_model45
            .iter()
            .filter(|source| source.active && !source.drawing_enabled)
            .map(|source| {
                (
                    source.source_entity_index,
                    source.entity_rng,
                    source.position,
                )
            })
            .collect::<Vec<_>>();
        self.authored_model45
            .retain(|source| source.drawing_enabled);
        for (slot, entity_rng, position) in hidden {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: position.x,
                y: position.y,
            });
            self.release_slot(slot, Some(entity_rng));
        }
    }

    /// Advance one authored model-13 emitter through the source action-19
    /// callback `sub_32F40`.  The qualified Level 2 row uses SEARCH.DAT
    /// class zero (the four centre cells), preserves the source LCG draw
    /// order, and allocates subtype-14 children only on the source's odd-life
    /// branch.  Cross-entity presentation (`sub_10C80`) is intentionally
    /// outside this typed state seam.
    pub fn step_authored_model13_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(source_index) = self
            .authored_model13
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let source_before = self.authored_model13[source_index];
        let life_before = source_before.life;
        let mut source = source_before;
        source.life = source.life.wrapping_sub(1);
        if life_before < 0 {
            source.drawing_enabled = false;
            // `DisableEntityDrawing04_57F10` only sets the hidden-drawing
            // bit. The source row remains in the entity arena and continues
            // through the cursor; reclaim is a separate reset/pool concern.
            source.active = true;
            self.authored_model13[source_index] = source;
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: source.position.x,
                    y: source.position.y,
                })
                .expect("Level 2 model-13 source slot fits the map chain");
            return true;
        }

        source.dword_0x10 = 0;
        // SEARCH.DAT class zero is the four-pixel centre block in the exact
        // row-major order produced by sub_10130 after sub_101C0 loading.
        for (offset_x, offset_y) in [(0_i32, 0_i32), (1, 0), (0, 1), (1, 1)] {
            source.entity_rng = next_rng16(source.entity_rng);
            if source.entity_rng % 0x9d < 79 {
                continue;
            }
            source.entity_rng = next_rng16(source.entity_rng);
            let child_x = i32::from(source.position.x) - 96
                + 192 * offset_x
                + i32::from(source.entity_rng % 0x81)
                - 64;
            source.entity_rng = next_rng16(source.entity_rng);
            let child_y = i32::from(source.position.y) - 96
                + 192 * offset_y
                + i32::from(source.entity_rng % 0x81)
                - 64;
            if source.life & 1 != 0 {
                let mut yaw = ((source.life / 2) & 1) << 8;
                while yaw < 0x800 {
                    let position = Position {
                        x: child_x as u16,
                        y: child_y as u16,
                        z: source.position.z,
                    };
                    let _ = self.allocate_model13_spawned_child(
                        source_slot,
                        source.entity_id,
                        position,
                        yaw,
                    );
                    yaw = yaw.wrapping_add(0x200);
                }
            }
        }
        source.position.z = terrain.ground_height(source.position);
        self.source_rng.insert(source_slot, source.entity_rng);
        source.phase = source.phase.wrapping_add(1);
        self.authored_model13[source_index] = source;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    pub(in crate::native_world) fn allocate_model13_spawned_child(
        &mut self,
        parent_entity_index: u16,
        parent_entity_id: u16,
        position: Position,
        yaw: i16,
    ) -> Option<u16> {
        // SetParticleSmoke3C first advances the process-global RNG for the
        // child's life, even if NewEvent cannot allocate; SetSmoke4 then
        // advances a successfully allocated row's own RNG for its speed.
        self.global_rng = next_rng32(self.global_rng);
        let max_life =
            i16::try_from(self.global_rng % 0x21 + 28).expect("model-13 child life fits");
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = next_rng16(self.new_event_rng(source_entity_index));
        let actual_speed =
            i16::try_from(entity_rng % 0x35 + 51).expect("model-13 child speed fits");
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.model13_spawned_children
            .push(Model13SpawnedChild {
                source_entity_index,
                entity_rng,
                source_word_30: 0,
                pending_damage: 0,
                pending_attacker_entity_index: 0,
                parent_entity_index,
                parent_entity_id: if parent_entity_index == 0 {
                    // A direct SetParticleSmoke3C call leaves NewEvent's id.
                    source_entity_index
                } else {
                    // The model19 eruption callback explicitly copies its id.
                    parent_entity_id
                },
                source_class: 10,
                model: 14,
                action: 14,
                max_life,
                life: max_life,
                max_speed: 30,
                actual_speed,
                dword_0x10: 0,
                particle_index: 9,
                entity_index: 9,
                subtype: 14,
                yaw,
                control_flags: 0x0002_0000,
                position,
                phase: source_entity_index as u8,
                drawing_enabled: true,
                active: true,
            });
        Some(source_entity_index)
    }

    /// Advance one model-14 child through the bounded source `sub_322A0`
    /// callback: signed life sentinel, upward movement, terrain clamp, and
    /// sprite index cadence. The callback has no cross-entity relations.
    pub fn step_model13_spawned_child_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(child_index) = self
            .model13_spawned_children
            .iter()
            .position(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        let mut child = self.model13_spawned_children[child_index];
        let life_before = child.life;
        child.life = child.life.wrapping_sub(1);
        if life_before < 0 {
            child.drawing_enabled = false;
            // The pinned disable helper hides the row but does not unlink or
            // reclaim it from the source arena.
            child.active = true;
            self.model13_spawned_children[child_index] = child;
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: child.position.x,
                    y: child.position.y,
                })
                .expect("Level 2 model-13 child slot fits the map chain");
            return true;
        }
        child.actual_speed = (child.actual_speed - 4).clamp(64, 128);
        let mut predicted = child.position;
        predicted.z = predicted
            .z
            .saturating_add(child.actual_speed)
            .max(terrain.ground_height(predicted));
        child.dword_0x10 += 1;
        if child.dword_0x10 < 16 {
            crate::move_entity(&mut predicted, child.yaw, 0, child.max_speed);
            child.max_speed = (child.max_speed - 52).clamp(30, 1024);
            if child.dword_0x10 & 1 == 0 && child.particle_index < 16 {
                child.particle_index += 1;
            }
        }
        if child.life < 6 && child.particle_index > 9 {
            child.particle_index -= 1;
        }
        child.position = predicted;
        child.phase = child.phase.wrapping_add(1);
        self.model13_spawned_children[child_index] = child;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: child.position.x,
                y: child.position.y,
            })
            .is_ok()
    }

    /// Advance one model-6 row through the pinned `sub_31760` callback.
    /// This preserves the signed life sentinel, the late-life countdown,
    /// source RNG cadence, class-9/model-14 child allocation, terrain-height
    /// projection, water disable, and map-link state. The source's
    /// `sub_5C870` player-distance mailbox and `sub_11400` attraction scan are
    /// intentionally separate cross-entity follow-up surfaces.
    pub fn step_authored_model6_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(source_index) = self
            .authored_model6
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let source_before = self.authored_model6[source_index];
        let life_before = source_before.life;
        let mut source = source_before;
        source.life = source.life.wrapping_sub(1);
        if life_before < 0 {
            source.active = false;
            self.authored_model6[source_index] = source;
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: false,
                    x: source.position.x,
                    y: source.position.y,
                })
                .expect("Level 2 model-6 source slot fits the map chain");
            return true;
        }

        // sub_5C870 updates the local player's minimum distance sidecar. The
        // typed economy does not own that nested player record, so preserve
        // the callback's state mutation here. The cross-entity sidecar bridge
        // is not implemented in this handler.
        if source.life < 12 {
            if source.dword_0x10 > 0 {
                source.dword_0x10 -= 1;
                source.particle_index = source.particle_index.wrapping_sub(1);
                let low_control = i8::from_le_bytes([source.control_flags as u8]);
                if low_control >= 0 {
                    source.entity_rng = next_rng16(source.entity_rng);
                    if source.entity_rng % 7 == 0 {
                        let child = self.allocate_model6_spawned_child(
                            source_slot,
                            source.entity_id,
                            source.position,
                        );
                        // NewEvent failure consumes no parent state beyond the
                        // source RNG write, matching the pinned branch.
                        let _ = child;
                    }
                }
            }
        } else if source.dword_0x10 <= 6 {
            source.dword_0x10 += 1;
            source.particle_index = source.particle_index.wrapping_add(1);
        }
        source.position.z = source
            .height_offset
            .wrapping_add(terrain.ground_height(source.position));
        if terrain.material_mask(source.position) == crate::WATER_AMBIENCE_MASK {
            source.active = false;
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: false,
                    x: source.position.x,
                    y: source.position.y,
                })
                .expect("Level 2 model-6 water disable fits the map chain");
        }
        self.source_rng.insert(source_slot, source.entity_rng);
        source.phase = source.phase.wrapping_add(1);
        self.authored_model6[source_index] = source;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    pub(in crate::native_world) fn allocate_model6_spawned_child(
        &mut self,
        parent_entity_index: u16,
        parent_entity_id: u16,
        position: Position,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: position.x,
                y: position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.source_phase_sidecars
            .insert(source_entity_index, source_entity_index as u8);
        self.model6_spawned_children.push(Model6SpawnedChild {
            source_entity_index,
            entity_rng,
            parent_entity_index,
            parent_entity_id,
            source_class: 9,
            model: 14,
            action: 15,
            max_life: 32,
            life: 15,
            actual_speed: 128,
            min_speed: 128,
            max_speed: 0,
            yaw: 0,
            height_offset: 0,
            dword_0x10: 100,
            // subtype-14's constructor sets particle 196; the parent then
            // copies that newly-created child's word-0x5A and adds two.
            particle_index: 198,
            control_flags: 0,
            position,
            active: true,
        });
        Some(source_entity_index)
    }
}
