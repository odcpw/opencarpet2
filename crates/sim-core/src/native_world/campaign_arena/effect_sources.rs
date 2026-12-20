//! Effect source construction and visits.
use crate::native_world::*;

impl WorldObjectState {
    /// Allocate the authored class-10/model-17 Meteor initialized by
    /// `AddMeteor_4ED70`.  The constructor is explicit in the pinned source:
    /// action/model 17, life/max-life 10, subspell 3000, and a map-linked
    /// position.  The authored parameter selectors are activation metadata,
    /// not constructor fields for this source row.
    pub fn allocate_authored_model17(
        &mut self,
        authored_index: u16,
        position: Position,
        _terrain: &SessionTerrain,
    ) -> Option<AuthoredModel17Source> {
        let source_entity_index = self.allocate_slot()?;
        Some(self.initialize_authored_model17(source_entity_index, authored_index, position))
    }

    pub(crate) fn initialize_authored_model17(
        &mut self,
        source_entity_index: u16,
        authored_index: u16,
        position: Position,
    ) -> AuthoredModel17Source {
        let entity_rng = self.new_event_rng(source_entity_index);
        let source = AuthoredModel17Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng,
            authored_index,
            source_class: 10,
            model: 17,
            action: 17,
            subspell_index: 3_000,
            max_life: 10,
            life: 10,
            dword_0x10: 0,
            control_flags: 0,
            shift_rot_x: 0,
            shift_rot_y: 0,
            yaw: 0,
            pitch: 0,
            target_source_entity_index: 0,
            source_byte_46: 0,
            position,
            phase: source_entity_index as u8,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model17.push(source);
        source
    }

    /// Advance one authored Meteor through pinned `sub_32880`.  SEARCH.DAT
    /// shape 0 is the four-cell 2x2 kernel centered at (15,15); the source's
    /// iterator executes the first three cells because its return value is
    /// tested for `== 1` before each child allocation.  The source RNG is
    /// advanced once before the walk, then once for each child coordinate.
    pub fn step_authored_model17_slot(&mut self, source_slot: u16) -> bool {
        let Some(source_index) = self
            .authored_model17
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let source_before = self.authored_model17[source_index];
        let mut source = source_before;
        source.life = source.life.wrapping_sub(1);
        if source.life < 0 {
            source.active = false;
            self.authored_model17[source_index] = source;
            return true;
        }

        if source.control_flags & 0x02 == 0 {
            // `sub_32880` sets byte 0 bit 1 and byte 2 bit 0, then prepares
            // sound 30.  The audio ledger owns presentation dispatch; the
            // raw source write belongs in this state tuple.
            source.control_flags |= 0x0001_0002;
        }
        let signed_term = 768_i32 * source.dword_0x10;
        let sign = signed_term.signum();
        source.shift_rot_x = i16::try_from((signed_term - sign * 5) >> 2)
            .expect("Level 2 Meteor shift rotation fits i16");
        source.shift_rot_y = 512;

        // Source AddE7EE0x( dword, dword ) walks the first three cells of
        // each SEARCH.DAT shape.  For shape zero these are (0,0), (1,0), and
        // (0,1), with a 160-unit cell stride and signed 96/64 offsets.
        source.entity_rng = next_rng16(source.entity_rng);
        for (offset_x, offset_y) in [(0_i32, 0_i32), (1, 0), (0, 1)] {
            source.entity_rng = next_rng16(source.entity_rng);
            let x_jitter = i32::from(source.entity_rng % 0x81);
            let child_x = i32::from(source.position.x) - 96 + 160 * offset_x + x_jitter - 64;
            source.entity_rng = next_rng16(source.entity_rng);
            let y_jitter = i32::from(source.entity_rng % 0x81);
            let child_y = i32::from(source.position.y) - 96 + 160 * offset_y + y_jitter - 64;
            let child_position = Position {
                x: child_x as u16,
                y: child_y as u16,
                z: source.position.z,
            };
            let _ = self.allocate_model0_child(
                source_slot,
                source.entity_id,
                source.yaw,
                child_position,
                0x0003_0080,
                512,
                512,
            );
        }
        source.dword_0x10 = (source.dword_0x10 + 2).rem_euclid(11);
        self.source_rng.insert(source_slot, source.entity_rng);
        source.phase = source.phase.wrapping_add(1);
        self.authored_model17[source_index] = source;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    pub(in crate::native_world) fn allocate_model0_child(
        &mut self,
        parent_entity_index: u16,
        parent_entity_id: u16,
        parent_yaw: i16,
        position: Position,
        control_flags: u32,
        shift_rot_x: i16,
        shift_rot_y: i16,
    ) -> Option<u16> {
        self.allocate_class10_model0_effect(
            parent_entity_index,
            parent_entity_id,
            parent_yaw,
            0,
            position,
            400,
            0,
            control_flags,
            shift_rot_x,
            shift_rot_y,
        )
    }

    /// Shared `NewAdd0A00_4E320` constructor carrier. Fireball and the
    /// authored producers allocate the same live class/model/action identity;
    /// only their copied parent, target, orientation, and payload differ.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::native_world) fn allocate_class10_model0_effect(
        &mut self,
        parent_entity_index: u16,
        parent_entity_id: u16,
        parent_yaw: i16,
        parent_pitch: i16,
        position: Position,
        subspell_index: u16,
        target_source_entity_index: u16,
        control_flags: u32,
        shift_rot_x: i16,
        shift_rot_y: i16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_class10_model0_effect(
            source_entity_index,
            parent_entity_index,
            parent_entity_id,
            parent_yaw,
            parent_pitch,
            position,
            subspell_index,
            target_source_entity_index,
            control_flags,
            shift_rot_x,
            shift_rot_y,
        )
    }

    /// Initialize NewAdd0A00 in an already allocated source-arena slot.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::native_world) fn initialize_class10_model0_effect(
        &mut self,
        source_entity_index: u16,
        parent_entity_index: u16,
        parent_entity_id: u16,
        parent_yaw: i16,
        parent_pitch: i16,
        position: Position,
        subspell_index: u16,
        target_source_entity_index: u16,
        control_flags: u32,
        shift_rot_x: i16,
        shift_rot_y: i16,
    ) -> Option<u16> {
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
        self.model17_spawned_children
            .push(Model17SpawnedChild {
                source_entity_index,
                entity_rng,
                parent_entity_index,
                parent_entity_id,
                source_class: 10,
                model: 0,
                action: 0,
                subspell_index,
                max_life: 8,
                life: 8,
                dword_0x10: 0,
                control_flags,
                shift_rot_x,
                shift_rot_y,
                yaw: parent_yaw,
                pitch: parent_pitch,
                source_word_2c: 0,
                target_source_entity_index,
                animation_frame: 0,
                position,
                phase: source_entity_index as u8,
                active: true,
            });
        #[cfg(test)]
        crate::native_world::area_damage::trace_fireball_impact_birth(
            self, source_entity_index, parent_entity_index, parent_entity_id,
        );
        Some(source_entity_index)
    }

    /// Source `sub_30D50` for the shared class-10/model-0 impact row. The
    /// callback owns its lifetime, one-shot damage/RNG/sound gate, vertical
    /// terrain settling, and drawing disable. The numeric scheduler owns the
    /// common phase increment; following-pass cleanup owns map unlink/free.
    pub(in crate::native_world) fn step_model17_spawned_child_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> crate::native_world::economy::damage::Class10Model0Step {
        let Some(child_index) = self
            .model17_spawned_children
            .iter()
            .position(|child| child.active && child.source_entity_index == source_slot)
        else {
            return crate::native_world::economy::damage::Class10Model0Step {
                live: false,
                first_impact: false,
                damage_pulse: false,
                owner_entity_index: 0,
                payload: 0,
                position: Position::default(),
            };
        };
        let mut child = self.model17_spawned_children[child_index];
        let mut first_impact = false;
        let mut damage_pulse = false;

        if child.dword_0x10 & 3 != 0 {
            child.dword_0x10 = child.dword_0x10.wrapping_sub(1);
        } else {
            child.life = child.life.wrapping_sub(1);
            if child.life < -1 {
                child.active = false;
            } else {
                child.control_flags &= !1;
                let ground = terrain.ground_height(child.position);
                if child.control_flags & 2 == 0 {
                    first_impact = true;
                    damage_pulse = child.control_flags & 0x0001_0000 == 0;

                    let terrain_type = terrain.terrain_type(child.position);
                    if terrain_type != 0
                        && !matches!(terrain_type, 10 | 11 | 26)
                        && (terrain_type < 6 || terrain_type > 0x22)
                    {
                        let tile = crate::Tile {
                            x: child.position.x.to_be_bytes()[0],
                            y: child.position.y.to_be_bytes()[0],
                        };
                        if terrain.angle_flags(tile) & 7 != 1
                            && child.position.z.wrapping_sub(ground) <= 128
                            && terrain.material_mask(child.position) & 1 == 0
                        {
                            // Source terrain debris consumes this draw before
                            // the mandatory word-0x2c draw. The visual debris
                            // is presentation-only in this authority layer.
                            child.entity_rng = next_rng16(child.entity_rng);
                        }
                    }

                    child.control_flags |= 2;
                    child.entity_rng = next_rng16(child.entity_rng);
                    child.source_word_2c = i16::try_from(child.entity_rng % 0x41)
                        .expect("Fireball impact displacement fits i16")
                        .wrapping_sub(32);
                }

                if child.position.z > ground {
                    child.position.z = child.position.z.wrapping_add(child.source_word_2c);
                }
                if child.position.z <= ground {
                    child.position.z = ground;
                }
                if let Some(ceiling) = terrain.ceiling_height(child.position) {
                    let ceiling_limit = ceiling.wrapping_sub(child.shift_rot_y);
                    if child.position.z > ceiling_limit {
                        child.position.z = ceiling_limit;
                    }
                }
            }
        }
        self.source_rng.insert(source_slot, child.entity_rng);
        self.model17_spawned_children[child_index] = child;
        if child.active {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: child.position.x,
                y: child.position.y,
            });
        }
        crate::native_world::economy::damage::Class10Model0Step {
            live: child.active,
            first_impact,
            damage_pulse,
            owner_entity_index: child.parent_entity_id,
            payload: child.subspell_index,
            position: child.position,
        }
    }

    /// Delegate the owned wind constructor while lending only source arena services.
    pub fn allocate_authored_model22(
        &mut self,
        authored_index: u16,
        axis_position: Position,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel22Source> {
        self.allocate_authored_wind(
            authored_index,
            axis_position,
            position,
            terrain,
            crate::world::fields::wind::Definition::default(),
        )
    }

    /// The authored production path supplies immutable field properties and
    /// dimensions derived from the retained, draw-consumed particle rows.
    pub(crate) fn allocate_authored_wind(
        &mut self,
        authored_index: u16,
        axis_position: Position,
        position: Position,
        terrain: &SessionTerrain,
        definition: crate::world::fields::wind::Definition,
    ) -> Option<AuthoredModel22Source> {
        let mut fields = std::mem::take(&mut self.fields);
        let result = fields.construct_wind(
            self,
            terrain,
            authored_index,
            axis_position,
            position,
            definition,
        );
        self.fields = fields;
        result
    }

    /// Preserve the MC2 adapter API; the field owner performs kinematics.
    pub fn step_authored_model22_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let mut fields = std::mem::take(&mut self.fields);
        let result = fields.step_wind(self, terrain, source_slot);
        if let Some(parent) = fields
            .authored_model22
            .iter_mut()
            .find(|s| s.active && s.source_entity_index == source_slot)
        {
            if parent.control_flags & ENTITY_DRAW_DISABLED_BIT == 0 {
                parent.phase = parent.phase.wrapping_add(1);
            }
        }
        self.fields = fields;
        result
    }

    /// Advance one class-10/model-75/action-82 child through `ApplyEvents`.
    /// Model 75 is rejected by the class-10 model-range gate before action
    /// dispatch, so the row is hidden and byte 0x3e advances. Class 10's
    /// action-82 slot is disabled; the similarly numbered class-5 slot is
    /// unrelated. No callback scans players, transfers a spell, draws RNG,
    /// emits audio, changes action/life, or settles terrain.
    pub fn step_model22_spawned_child_slot(&mut self, source_slot: u16) -> bool {
        let Some(child) = self
            .fields
            .model22_spawned_children
            .iter_mut()
            .find(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        child.drawing_enabled = false;
        child.phase = child.phase.wrapping_add(1);
        self.source_rng.insert(source_slot, child.entity_rng);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: child.active,
                x: child.position.x,
                y: child.position.y,
            })
            .expect("Level 2 wind child slot fits the map chain");
        true
    }

    /// Allocate the authored class-10/model-76 Fire Spheres root plus its
    /// exact 25 linked model-77 children. Source 4F2A0 requires 26 ordinary
    /// free addresses before entering the constructor.
    pub fn allocate_authored_model76(
        &mut self,
        authored_index: u16,
        position: Position,
        _terrain: &SessionTerrain,
    ) -> Option<AuthoredModel76Source> {
        if self.slots.free_slots.len() < 1 + MODEL76_CHILD_COUNT {
            return None;
        }
        let state_before = self.clone();
        let mut slots = [0; 1 + MODEL76_CHILD_COUNT];
        for slot in &mut slots {
            let Some(allocated) = self.allocate_slot() else {
                *self = state_before;
                return None;
            };
            *slot = allocated;
        }
        let result = self.initialize_authored_model76_slots(authored_index, position, slots);
        if result.is_none() {
            *self = state_before;
        }
        result
    }

    /// Initialize only addresses already allocated by NewEvent. Runtime
    /// callers use SourceArena so retained raw rows are overwritten too;
    /// import/economy callers share these same constructor fields.
    pub(crate) fn initialize_authored_model76_slots(
        &mut self,
        authored_index: u16,
        position: Position,
        slots: [u16; 1 + MODEL76_CHILD_COUNT],
    ) -> Option<AuthoredModel76Source> {
        let source_entity_index = slots[0];
        let entity_rng = self.new_event_rng(source_entity_index);
        let root_position = position;
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: root_position.x,
                y: root_position.y,
            })
            .is_err()
        {
            return None;
        }
        let root = AuthoredModel76Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng,
            authored_index,
            source_class: 10,
            model: 76,
            action: 83,
            max_life: 80,
            life: 80,
            subspell_index: 70,
            actual_speed: 40,
            minimum_speed: 480,
            maximum_speed: 192,
            word_0x2c: 192,
            font_type_index: 18,
            state: 0,
            target_entity_index: 0,
            target_position: root_position,
            target_pitch: 0,
            target_height_offset: 0,
            target_control_flags: ENTITY_DRAW_DISABLED_BIT,
            target_life: -1,
            shift_rot_x: 640,
            shift_rot_y: 640,
            yaw: 0,
            pitch: 0,
            position: root_position,
            phase: source_entity_index as u8,
            control_flags: 1,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model76.push(root);
        for (index, child_slot) in slots.into_iter().skip(1).enumerate() {
            let row_index = u8::try_from(index / 5).expect("model-76 child row fits");
            let column_index = u8::try_from(index % 5).expect("model-76 child column fits");
            let child_rng = next_rng16(entity_rng);
            let orbit = i16::try_from((child_rng & 0x3f) + 84).expect("model-76 orbit fits");
            let (yaw, pitch, roll, fov, _) = match row_index {
                0 => (
                    wrap_source_angle(512 - 96 * i16::from(column_index)),
                    0,
                    orbit,
                    0,
                    if column_index == 0 {
                        0x0000_0008
                    } else {
                        0x0080_0000
                    },
                ),
                1 => (
                    512,
                    wrap_source_angle(512 - 96 * i16::from(column_index)),
                    0,
                    orbit,
                    0x0080_0000,
                ),
                2 => (
                    0,
                    wrap_source_angle(-96 * i16::from(column_index)),
                    0,
                    orbit,
                    if column_index == 0 {
                        0x0000_0008
                    } else {
                        0x0080_0000
                    },
                ),
                3 => (
                    256,
                    wrap_source_angle(256 - 96 * i16::from(column_index)),
                    0,
                    orbit,
                    0x0080_0000,
                ),
                _ => (
                    768,
                    wrap_source_angle(768 - 96 * i16::from(column_index)),
                    0,
                    orbit,
                    0x0080_0000,
                ),
            };
            let mut child_position = root_position;
            crate::move_entity(&mut child_position, yaw, pitch, root.word_0x2c);
            let child = Model76Child {
                source_entity_index: child_slot,
                entity_id: root.entity_id,
                entity_rng: child_rng,
                parent_entity_index: source_entity_index,
                parent_entity_id: root.entity_id,
                pending_damage: 0,
                pending_damage_owner: 0,
                source_class: 10,
                model: 77,
                action: 84,
                max_life: root.max_life,
                life: root.life,
                subspell_index: root.subspell_index,
                actual_speed: root.actual_speed,
                minimum_speed: root.minimum_speed,
                maximum_speed: root.maximum_speed,
                word_0x2c: 0,
                row_index,
                column_index,
                chain_index: u8::try_from(index).expect("model-76 child index fits"),
                visual_index: 340,
                yaw,
                pitch,
                roll,
                fov,
                collision_yaw: 0,
                collision_pitch: 0,
                collision_roll: 0,
                collision_fov: 0,
                shift_rot_x: root.shift_rot_x,
                shift_rot_y: root.shift_rot_y,
                position: child_position,
                phase: index as u8,
                control_flags: if column_index == 0 { 12 } else { 0x0080_0004 },
                drawing_enabled: true,
                active: true,
            };
            if self
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: child_slot,
                    active: true,
                    x: child_position.x,
                    y: child_position.y,
                })
                .is_err()
            {
                return None;
            }
            self.source_rng.insert(child_slot, child_rng);
            self.model76_children.push(child);
        }
        // AddFireSpheres publishes its root after the copied child chain.
        self.map_chains.set_map_entity_unlink(source_entity_index);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: root_position.x,
                y: root_position.y,
            })
            .expect("Fire Spheres root keeps its fixed map slot");
        self.authored_model76
            .iter()
            .find(|source| source.source_entity_index == source_entity_index)
            .copied()
    }

    pub(in crate::native_world) fn allocate_model76_tail_spawn(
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
        self.model76_tail_spawns.push(Model76TailSpawn {
            source_entity_index,
            entity_rng,
            parent_entity_index,
            parent_entity_id,
            source_class: 10,
            model: 0,
            action: 0,
            subspell_index: 400,
            max_life: 8,
            life: 8,
            shift_rot_x: 128,
            shift_rot_y: 128,
            particle_index: 7,
            position,
            phase: source_entity_index as u8,
            control_flags: 0x0002_0000,
            active: true,
        });
        Some(source_entity_index)
    }

    pub(in crate::native_world) fn disable_model76_cluster(&mut self, parent_entity_index: u16) {
        if let Some(parent) = self
            .authored_model76
            .iter_mut()
            .find(|source| source.source_entity_index == parent_entity_index)
        {
            parent.drawing_enabled = false;
            parent.active = false;
        }
        for child in self
            .model76_children
            .iter_mut()
            .filter(|child| child.parent_entity_index == parent_entity_index)
        {
            child.drawing_enabled = false;
            child.active = false;
        }
    }

    /// Advance one Fire Spheres root through the pinned `sub_339B0` root
    /// callback: target-follow/clamp, expanding orbit, child movement order,
    /// terminal `word_0x2c` countdown, model-0 tail spawn, and whole-cluster
    /// disable semantics.
    pub fn step_authored_model76_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(source_index) = self
            .authored_model76
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let mut source = self.authored_model76[source_index];
        let target_live = source.target_entity_index != 0
            && source.target_life >= 0
            && source.target_control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
        if source.state == 0 {
            if source.target_entity_index != 0 {
                if !target_live {
                    source.state = 2;
                } else {
                    source.maximum_speed = (source.target_pitch >> 1).max(128);
                    source.minimum_speed = ((6 * source.target_pitch) >> 2).min(640);
                    source.position = source.target_position;
                    source.position.z = source.position.z.wrapping_add(source.target_height_offset);
                    source.state = 1;
                }
            } else {
                source.state = 1;
            }
        }
        if source.state != 2 && source.target_entity_index != 0 {
            if !target_live {
                source.state = 2;
            } else {
                source.position = source.target_position;
                source.position.z = source.position.z.wrapping_add(source.target_height_offset);
            }
        }
        if source.state == 2 {
            if source.font_type_index < 0 {
                source.font_type_index = source.font_type_index.wrapping_neg();
            }
            source.word_0x2c = source
                .word_0x2c
                .wrapping_sub(i16::from(source.font_type_index));
            if source.word_0x2c < 0 {
                let _ = self.allocate_model76_tail_spawn(
                    source_slot,
                    source.entity_id,
                    source.position,
                );
                self.disable_model76_cluster(source_slot);
                self.map_chains
                    .sync_entity(RenderableMapSeed {
                        entity_index: source_slot,
                        active: false,
                        x: source.position.x,
                        y: source.position.y,
                    })
                    .expect("Level 2 model-76 source slot fits the map chain");
                for child in self
                    .model76_children
                    .iter()
                    .filter(|child| child.parent_entity_index == source_slot)
                {
                    self.map_chains
                        .sync_entity(RenderableMapSeed {
                            entity_index: child.source_entity_index,
                            active: false,
                            x: child.position.x,
                            y: child.position.y,
                        })
                        .expect("Level 2 model-76 child slot fits the map chain");
                }
                return true;
            }
            source.phase = source.phase.wrapping_add(1);
            self.authored_model76[source_index] = source;
            self.source_rng.insert(source_slot, source.entity_rng);
            return true;
        }

        let ground = terrain.ground_height(source.position);
        let minimum_z = i32::from(ground) + i32::from(source.word_0x2c);
        if i32::from(source.position.z) < minimum_z {
            source.position.z = minimum_z.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        }
        if let Some(ceiling) = terrain.ceiling_height(source.position) {
            let maximum_z = i32::from(ceiling) - i32::from(source.word_0x2c);
            if i32::from(source.position.z) > maximum_z {
                source.position.z =
                    maximum_z.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
            }
        }
        let next_word_0x2c = source
            .word_0x2c
            .wrapping_add(i16::from(source.font_type_index));
        if next_word_0x2c > source.minimum_speed {
            source.word_0x2c = source.minimum_speed;
            source.font_type_index = source.font_type_index.wrapping_neg();
        } else if next_word_0x2c < source.maximum_speed {
            source.word_0x2c = source.maximum_speed;
            source.font_type_index = source.font_type_index.wrapping_neg();
        } else {
            source.word_0x2c = next_word_0x2c;
        }

        source.yaw = wrap_source_angle(source.yaw.wrapping_add(22));
        source.pitch = wrap_source_angle(source.pitch.wrapping_add(16));
        let mut child_sync_rows = Vec::new();
        for child in self
            .model76_children
            .iter_mut()
            .filter(|child| child.active && child.parent_entity_index == source_slot)
        {
            child.yaw = wrap_source_angle(child.yaw.wrapping_add(child.roll));
            child.pitch = wrap_source_angle(child.pitch.wrapping_add(child.fov));
            let mut child_position = source.position;
            crate::move_entity(
                &mut child_position,
                wrap_source_angle(child.yaw.wrapping_add(source.yaw)),
                wrap_source_angle(child.pitch.wrapping_add(source.pitch)),
                source.word_0x2c,
            );
            child.position = child_position;
            child.phase = child.phase.wrapping_add(1);
            child_sync_rows.push((
                child.source_entity_index,
                child.position.x,
                child.position.y,
            ));
        }
        for (child_slot, x, y) in child_sync_rows {
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: child_slot,
                    active: true,
                    x,
                    y,
                })
                .expect("Level 2 model-76 child slot fits the map chain");
        }
        // Pinned `sub_33C00` probes each column-0 child through the shared
        // `sub_10C80` collision/effect owner.  This Level 2 slice has no
        // generic runtime collision owner for authored model-76 rows yet, so
        // it deliberately records only the source movement/map state here;
        // no synthetic hit or damage event is emitted.
        source.life = source.life.wrapping_sub(1);
        if source.life < 1 {
            source.state = 2;
        }
        source.phase = source.phase.wrapping_add(1);
        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_model76[source_index] = source;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }

    /// The linked Fire Spheres children are positioned by the root callback.
    /// Their individual cursor visits are still observable in the live arena,
    /// but have no additional bounded behavior beyond phase retention.
    pub fn step_model76_child_slot(&mut self, source_slot: u16) -> bool {
        let Some(child) = self
            .model76_children
            .iter_mut()
            .find(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        child.phase = child.phase.wrapping_add(1);
        true
    }

    /// Advance the Fire Spheres terminal model-0 tail through the same bounded
    /// life/reclaim seam used for other model-0 rows in this Rust campaign
    /// path. Terrain-side effects remain a separate follow-up.
    pub fn step_model76_tail_spawn_slot(&mut self, source_slot: u16) -> bool {
        let Some(tail) = self
            .model76_tail_spawns
            .iter_mut()
            .find(|tail| tail.active && tail.source_entity_index == source_slot)
        else {
            return false;
        };
        tail.life = tail.life.wrapping_sub(1);
        if tail.life < -1 {
            tail.active = false;
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: false,
                    x: tail.position.x,
                    y: tail.position.y,
                })
                .expect("Level 2 model-76 tail slot fits the map chain");
            return true;
        }
        tail.phase = tail.phase.wrapping_add(1);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: tail.position.x,
                y: tail.position.y,
            })
            .is_ok()
    }

    /// Advance the generated class-9/model-14 child through `sub_322A0`.
    pub fn step_model6_spawned_child_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(child_index) = self
            .model6_spawned_children
            .iter()
            .position(|child| child.active && child.source_entity_index == source_slot)
        else {
            return false;
        };
        let mut child = self.model6_spawned_children[child_index];
        let life_before = child.life;
        child.life = child.life.wrapping_sub(1);
        if life_before < 0 {
            child.active = false;
            child.control_flags |= ENTITY_DRAW_DISABLED_BIT;
            self.model6_spawned_children[child_index] = child;
            return true;
        }
        child.actual_speed = (child.actual_speed - 4).clamp(64, 128);
        child.position.z = child.position.z.wrapping_add(child.actual_speed);
        let ground = terrain.ground_height(child.position);
        if child.position.z < ground {
            child.position.z = ground;
        }
        child.dword_0x10 += 1;
        if child.dword_0x10 < 16 {
            crate::move_entity(&mut child.position, child.yaw, 0, child.max_speed);
            child.max_speed = (child.max_speed - 52).clamp(30, 1024);
            if child.dword_0x10 & 1 == 0 && child.particle_index < 16 {
                child.particle_index += 1;
            }
        }
        if child.life < 6 && child.particle_index > 9 {
            child.particle_index -= 1;
        }
        self.model6_spawned_children[child_index] = child;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: child.position.x,
                y: child.position.y,
            })
            .is_ok()
    }

    /// Reveal the captured class-14 exit portal by clearing the constructor's
    /// source no-draw bit. The portal row remains the sole visibility
    /// authority consumed by presentation.
    pub fn reveal_authored_class14_slot(&mut self, source_slot: u16) -> bool {
        let Some(source) = self.authored_class14.iter_mut().find(|source| {
            source.source_entity_index == source_slot
                && source.active
                && matches!(source.model, 3 | 4)
        }) else {
            return false;
        };
        source.reveal_portal()
    }

    /// Apply `DisableEntityDrawing04_57F10` to an authored class-14 row. The
    /// source callback changes only the drawing bit; the row stays allocated
    /// and map-linked until the next UpdateEntities reclaim prologue.
    pub fn deactivate_authored_class14_slot(&mut self, source_slot: u16) -> bool {
        let Some(source) = self
            .authored_class14
            .iter_mut()
            .find(|source| source.source_entity_index == source_slot && source.active)
        else {
            return false;
        };
        source.hide();
        true
    }

    /// Allocate a separately dispatched class-10/model-74/action-72 effect.
    /// The caller supplies the already source-derived payload; this method
    /// owns the shared NewEvent slot/RNG, map link, and reclaim identity just
    /// like the other dynamic Level 2 rows. Class-15/action-36 never calls it.
    pub fn allocate_beyond_sight_pulse_effect(
        &mut self,
        holder_entity_index: u16,
        parent_entity_index: u16,
        parent_entity_id: u16,
        subspell_index: u16,
        life: i16,
        effect_parameter: u8,
        actual_speed: i16,
        position: Position,
        axis_position: Position,
        yaw: i16,
        pitch: i16,
    ) -> Option<BeyondSightPulseEffect> {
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
        let effect = BeyondSightPulseEffect {
            source_entity_index,
            entity_rng,
            holder_entity_index,
            parent_entity_index,
            parent_entity_id,
            source_class: 10,
            model: 74,
            origin_subtype: 25,
            subspell_index,
            life,
            effect_parameter,
            actual_speed,
            position,
            axis_position,
            yaw,
            pitch,
            sound_id: 9,
            active: true,
        };
        self.source_phase_sidecars
            .insert(source_entity_index, source_entity_index as u8);
        self.source_rng.insert(source_entity_index, entity_rng);
        self.beyond_sight_effects.push(effect);
        Some(effect)
    }

    /// The separate action-72/model-74 effect has no generic movement callback
    /// in this bounded slice; keep its payload live and map-linked for a
    /// future admitted dispatcher without mutating constructor fields.
    pub fn step_beyond_sight_pulse_effect_slot(&mut self, source_slot: u16) -> bool {
        let Some(effect) = self
            .beyond_sight_effects
            .iter()
            .find(|effect| effect.active && effect.source_entity_index == source_slot)
            .copied()
        else {
            return false;
        };
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: effect.position.x,
                y: effect.position.y,
            })
            .is_ok()
    }

    /// Advance one class-10/model-54/69 temporary field through
    /// `sub_38D80`. Eligible mana spheres receive one source-linked attraction
    /// mailbox in source order; an already-targeted sphere is left untouched.
    pub fn step_mana_attraction_slot(&mut self, source_slot: u16) -> bool {
        self.step_mana_attraction_slot_with_membership(source_slot, None)
    }

    /// Advance one attraction field using the model-39 membership rebuilt at
    /// the beginning of the ordinary `UpdateEntities_57730` pass. New spheres
    /// allocated during that pass remain eligible for their own higher-slot
    /// callbacks, but cannot become field candidates until the next pass
    /// rebuilds the source-linked membership list.
    pub fn step_mana_attraction_slot_with_sphere_membership(
        &mut self,
        source_slot: u16,
        sphere_membership: &BTreeSet<u16>,
    ) -> bool {
        self.step_mana_attraction_slot_with_membership(source_slot, Some(sphere_membership))
    }

    pub(in crate::native_world) fn step_mana_attraction_slot_with_membership(
        &mut self,
        source_slot: u16,
        sphere_membership: Option<&BTreeSet<u16>>,
    ) -> bool {
        let Some(field_index) = self
            .mana_attraction_fields
            .iter()
            .position(|field| field.active && field.source_entity_index == source_slot)
        else {
            return false;
        };
        let (position, radius_squared, action, life_before) = {
            let field = self.mana_attraction_fields[field_index];
            (
                field.position,
                field.radius_squared,
                field.action,
                field.life,
            )
        };
        debug_assert!(matches!(
            action,
            MANA_ATTRACTION_ACTION | MANA_ATTRACTION_ALIAS_ACTION
        ));

        // `sub_38D80` decrements before testing the signed life sentinel. A
        // zero-life row therefore gets one final producer pass; the next
        // cursor visit disables it and returns the slot to the arena stack.
        if let Some(field) = self.mana_attraction_fields.get_mut(field_index) {
            field.life = field.life.saturating_sub(1);
            if life_before < 0 {
                field.active = false;
                return true;
            }
        }

        for sphere in self.spheres.iter_mut().filter(|sphere| {
            sphere.active
                && sphere.attraction_source_entity_index == 0
                && sphere_membership.map_or(true, |membership| {
                    membership.contains(&sphere.source_entity_index)
                })
        }) {
            let distance_squared = wrapping_xy_distance(position, sphere.position);
            if distance_squared < radius_squared {
                let distance = crate::legacy_sqrt(distance_squared);
                sphere.attraction_step =
                    u16::try_from(distance.min(42)).expect("Level 2 attraction step fits u16");
                sphere.attraction_distance_high = u16::try_from(distance >> 16)
                    .expect("Level 2 attraction distance high word fits u16");
                sphere.attraction_source_entity_index = source_slot;
            }
        }
        true
    }

    /// Allocate the source class-15 row created by `sub_69250`. This uses the
    /// same free stack, constructor RNG, map chain, and failure transaction as
    /// every other Level 2 `NewEvent_4A050` allocation.
    pub fn allocate_spell_replacement(
        &mut self,
        family: u8,
        parent_entity_index: u16,
        position: Position,
    ) -> Option<SpellReplacement> {
        if family >= 26 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let replacement = SpellReplacement {
            source_entity_index,
            entity_rng,
            parent_entity_index,
            position,
            family,
            action: family.saturating_mul(3).saturating_add(2),
            phase: source_entity_index as u8,
            control_flags: 0,
            active: true,
        };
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
        self.spell_replacements.push(replacement);
        Some(replacement)
    }

    /// Convert one persistent pickup source into its holder action after the
    /// shared `sub_68FF0` transition. The source row remains in the live
    /// arena (the new replacement is the row that carries the persistent
    /// action), so the cursor can still observe its phase/map writes.
    pub fn mark_spell_replacement_acquired(
        &mut self,
        source_slot: u16,
        holder_action: u8,
    ) -> Option<Position> {
        let replacement = self.spell_replacements.iter_mut().find(|replacement| {
            replacement.active && replacement.source_entity_index == source_slot
        })?;
        replacement.action = holder_action;
        Some(replacement.position)
    }

    /// The family callback remains outside this bounded allocator slice. The
    /// source cursor still visits the live row and preserves source phase/map
    /// state; no invented spell effect is emitted here.
    pub fn step_spell_replacement_slot(&mut self, source_slot: u16) -> bool {
        let Some(replacement) = self.spell_replacements.iter_mut().find(|replacement| {
            replacement.active && replacement.source_entity_index == source_slot
        }) else {
            return false;
        };
        replacement.phase = replacement.phase.wrapping_add(1);
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: replacement.position.x,
                y: replacement.position.y,
            })
            .is_ok()
    }
}
