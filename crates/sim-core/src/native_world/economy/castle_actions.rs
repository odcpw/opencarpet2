//! Castle root actions, stage loss and controller-chain lifetime.

use crate::native_world::*;

impl WorldObjectState {
    /// Enter the source model-41 defense-child state (`state 5`).
    pub fn start_castle_defense_child(&mut self, castle_slot: u16) -> bool {
        let Some(castle) = self.castle_at_mut(castle_slot) else {
            return false;
        };
        if castle.action != 5 || castle.build_state != 4 {
            return false;
        }
        castle.build_state = 5;
        true
    }

    pub(crate) fn advance_castle_phase(&mut self, castle_slot: u16) {
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            castle.phase = castle.phase.wrapping_add(1);
        }
    }

    pub(crate) fn sync_castle_child_map(&mut self, child: CastleChild) {
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: child.source_entity_index,
                active: child.active,
                x: child.position.x,
                y: child.position.y,
            })
            .expect("Castle child source slot fits the map chain");
    }

    /// Retire the source `word_0x34_52` controller chain by following each
    /// model-79 child's `word_0x34_52` successor.  `sub_613D0` does not use
    /// `parentId` as a release set: defenders, model-15 auxiliaries, and any
    /// other source-owned rows remain for the following `sub_5FF50` walk.
    pub(crate) fn retire_castle_controller_chain(&mut self, castle_slot: u16) {
        let mut current_slot = self
            .castle_entry(castle_slot)
            .map_or(0, |castle| castle.controller_chain_head);
        let mut visited = BTreeSet::new();
        let mut retired_slots = BTreeSet::new();
        while current_slot != 0 && visited.insert(current_slot) {
            let Some(child) = self
                .castle_children
                .iter()
                .find(|child| {
                    child.source_entity_index == current_slot
                        && child.source_class == 10
                        && child.model == 79
                })
                .copied()
            else {
                break;
            };
            current_slot = child.chain_next_slot;
            if !child.active {
                continue;
            }
            if let Some(installed) = self
                .castle_children
                .iter_mut()
                .find(|installed| installed.source_entity_index == child.source_entity_index)
            {
                installed.active = false;
            }
            self.sync_castle_child_map(CastleChild {
                active: false,
                ..child
            });
            self.release_slot(child.source_entity_index, None);
            retired_slots.insert(child.source_entity_index);
        }
        if !retired_slots.is_empty() {
            // `sub_613D0` follows each controller through `sub_57F20`, which
            // removes the source row as it returns the slot to NewEvent. Do
            // the same immediately here. Leaving the inactive typed row in
            // the vector lets the later pass reclaim it after a same-pass
            // allocation has reused the slot, unlinking a live successor.
            self.castle_children
                .retain(|child| !retired_slots.contains(&child.source_entity_index));
        }
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            castle.controller_chain_slots = [0; 8];
            castle.controller_chain_count = 0;
            castle.controller_chain_head = 0;
            castle.controller_chain_tail = 0;
        }
    }

    /// Port the allocation-independent part of `sub_605E0`: reducing the
    /// current stage capacity by ten percent before `sub_5FD00` releases any
    /// overflow, then restoring the old capacity for the following stage
    /// table. No-free arenas still complete this state transition; only the
    /// optional mana-sphere allocations are allowed to fail.
    pub(crate) fn prepare_castle_stage_destruction(
        &mut self,
        castle_slot: u16,
        terrain: &SessionTerrain,
        reset_free_slots: &[u16],
    ) {
        let Some(snapshot) = self.castle_at(castle_slot).copied() else {
            return;
        };
        if snapshot.level == 0 {
            return;
        }
        let reduced_capacity = snapshot
            .mana_capacity
            .saturating_sub(snapshot.mana_capacity / 10);
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            castle.mana_capacity = reduced_capacity;
        }
        self.release_castle_excess_mana(castle_slot, terrain, reset_free_slots);
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            castle.mana_capacity = snapshot.mana_capacity;
        }
        self.events
            .push(EconomyEvent::CastleDestructionSound {
                source_entity_index: castle_slot,
                sound_id: 30,
            });
    }

    /// Rebuild the downgraded model-79 chain from `sub_613D0` immediately
    /// after `sub_605E0` removes a stage. This is independent of model-42
    /// construction and therefore remains observable even when the source
    /// arena could not allocate every optional child.
    pub(crate) fn spawn_castle_controller_chain(
        &mut self,
        snapshot: CastleState,
        level: u8,
        terrain: &SessionTerrain,
    ) {
        let Some((selected_level, source_byte_43)) = castle_controller_selection(
            level,
            self.castle_controller_coefficients_for_owner(snapshot.owner_entity_index),
        ) else {
            return;
        };
        let (controller_width, controller_height) =
            castle_controller_dimensions(selected_level);
        let center_x = snapshot.position.x.wrapping_add(128).to_be_bytes()[0];
        let center_y = snapshot.position.y.wrapping_add(128).to_be_bytes()[0];
        let start_x = center_x.wrapping_sub(controller_width / 2);
        let start_y = center_y.wrapping_sub(controller_height / 2);
        let mut controller_slots = [0_u16; 8];
        let mut controller_count = 0_u8;
        let mut previous_child_index: Option<usize> = None;
        let mut previous_slot = snapshot.source_entity_index;
        for &(offset_x, offset_y) in castle_controller_points(selected_level) {
            let Some(stage_slot) = self.allocate_slot() else {
                break;
            };
            let stage_position = Position {
                x: u16::from(start_x.wrapping_add_signed(offset_x)) << 8,
                y: u16::from(start_y.wrapping_add_signed(offset_y)) << 8,
                z: 0,
            };
            let ground = terrain.ground_height(stage_position);
            let stage_child = CastleChild {
                source_entity_index: stage_slot,
                entity_rng: self.new_event_rng(stage_slot),
                id_entity_index: snapshot.source_id_entity_index,
                source_class: 10,
                // `sub_613D0` links controller rows through word32/word34;
                // NewEvent leaves parentId zero for this constructor.
                parent_entity_index: 0,
                owner_entity_index: snapshot.owner_entity_index,
                player_entity_index: 0,
                position: Position {
                    z: ground.saturating_add(crate::spells::castle::source::castle_defense_ground_clearance(u16::from(selected_level))),
                    ..stage_position
                },
                axis_position: Position::default(),
                model: crate::spells::castle::source::CASTLE_DEFENSE_MODEL,
                action: crate::spells::castle::source::CASTLE_DEFENSE_ACTION,
                mana: 0,
                max_mana: 0,
                life: crate::spells::castle::source::CASTLE_DEFENSE_MAX_LIFE,
                max_life: crate::spells::castle::source::CASTLE_DEFENSE_MAX_LIFE,
                speed: CASTLE_CHILD_DEFAULT_SPEED,
                target_sphere_slot: 0,
                pending_damage: 0,
                pending_attacker_entity_index: 0,
                damage_attacker_entity_index: 0,
                killer_entity_index: 0,
                source_byte_3e: stage_slot as u8,
                source_byte_39: 0,
                source_byte_3b: 0,
                cave_collision_cooldown: 0,
                source_dword_10: 0,
                source_word_2e: 0,
                construction_target_height: 0,
                source_subspell_index: 0,
                yaw: 0,
                roll: 0,
                visual_index: 0,
                control_flags: 0,
                chain_previous_slot: previous_slot,
                chain_next_slot: 0,
                source_byte_43,
                source_word_4a: u16::from(selected_level),
                active: true,
            };
            self.sync_castle_child_map(stage_child);
            self.castle_children.push(stage_child);
            let child_index = self.castle_children.len() - 1;
            if let Some(previous_index) = previous_child_index {
                self.castle_children[previous_index].chain_next_slot = stage_slot;
            }
            previous_child_index = Some(child_index);
            previous_slot = stage_slot;
            controller_slots[usize::from(controller_count)] = stage_slot;
            controller_count = controller_count.saturating_add(1);
        }
        if let Some(castle) = self.castle_entry_mut(snapshot.source_entity_index) {
            castle.controller_chain_slots = controller_slots;
            castle.controller_chain_count = controller_count;
            castle.controller_chain_head = controller_slots[0];
            castle.controller_chain_tail = if controller_count == 0 {
                0
            } else {
                controller_slots[usize::from(controller_count - 1)]
            };
        }
    }

    pub(crate) fn step_castle_action_with_site(
        &mut self,
        castle_slot: u16,
        terrain: &mut SessionTerrain,
        reset_free_slots: &[u16],
        site_clear: bool,
        consumer: &mut dyn crate::native_world::player_spell_state::CastleSourceConsumer,
    ) -> bool {
        let Some(snapshot) = self.castle_at(castle_slot).copied() else {
            return false;
        };
        // EndOfCastleProjectile_5F8F0 writes this relation on every
        // zero-timer action-4 visit, including lethal and upgrade exits.
        if snapshot.action == 4 && snapshot.timer == 0 {
            self.castle_entry_mut(castle_slot)
                .expect("Castle remains installed")
                .player_entity_index = snapshot.source_id_entity_index;
        }
        match snapshot.action {
            5 if snapshot.build_state == 0 || snapshot.build_state == 3 => {
                if snapshot.build_state == 3 {
                    // 5FA70 calls 5F890 even when model-42 allocation fails.
                    consumer.holder_busy(self, snapshot);
                }
                self.begin_castle_stage_with_site(
                    castle_slot,
                    terrain,
                    site_clear,
                    snapshot.build_state,
                )
            }
            5 if snapshot.build_state == 2 => {
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.action = 4;
                castle.build_state = 0;
                castle.source_word_2e = 0;
                castle.shift_yaw = -8_192;
                castle.shift_fov = 0x4000;
                self.advance_castle_phase(castle_slot);
                true
            }
            5 if snapshot.build_state == 1 => {
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.position.z = terrain.ground_height(castle.position);
                self.advance_castle_phase(castle_slot);
                true
            }
            5 if snapshot.build_state == 4 => {
                self.castle_entry_mut(castle_slot)
                    .expect("Castle remains installed")
                    .position
                    .z = terrain.ground_height(snapshot.position);
                // BeginOfCastleCreation_5FA70 scans the class-10/model-42
                // list only every 32 source visits. The ordinary epilogue
                // still advances phase on the intervening visits.
                if snapshot.phase & 0x1f != 0
                    || self
                        .castle_children
                        .iter()
                        .any(|child| child.active && child.model == 42)
                {
                    self.advance_castle_phase(castle_slot);
                    return true;
                }
                self.castle_entry_mut(castle_slot)
                    .expect("Castle remains installed")
                    .build_state = 3;
                self.advance_castle_phase(castle_slot);
                true
            }
            5 if snapshot.build_state == 5 => {
                let Some(child_slot) = self.allocate_slot() else {
                    self.advance_castle_phase(castle_slot);
                    return false;
                };
                let defense_child = CastleChild {
                    source_entity_index: child_slot,
                    entity_rng: self.new_event_rng(child_slot),
                    id_entity_index: snapshot.source_id_entity_index,
                    source_class: 10,
                    parent_entity_index: snapshot.source_entity_index,
                    owner_entity_index: snapshot.owner_entity_index,
                    player_entity_index: 0,
                    position: snapshot.anchor_position,
                    axis_position: Position::default(),
                    model: 41,
                    action: 43,
                    mana: 0,
                    max_mana: 0,
                    life: 100_000,
                    max_life: 100_000,
                    speed: CASTLE_CHILD_DEFAULT_SPEED,
                    target_sphere_slot: 0,
                    pending_damage: 0,
                    pending_attacker_entity_index: 0,
                    damage_attacker_entity_index: 0,
                    killer_entity_index: 0,
                    source_byte_3e: child_slot as u8,
                    source_byte_39: 0,
                    source_byte_3b: 0,
                    cave_collision_cooldown: snapshot.level.max(1),
                    source_dword_10: 0,
                    source_word_2e: 0,
                    construction_target_height: 0,
                    source_subspell_index: 0,
                    yaw: 0,
                    roll: 0,
                    visual_index: 0,
                    control_flags: 0,
                    chain_previous_slot: 0,
                    chain_next_slot: 0,
                    source_byte_43: 0,
                    source_word_4a: 0,
                    active: true,
                };
                self.sync_castle_child_map(defense_child);
                self.castle_children.push(defense_child);
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.defense_slot = child_slot;
                castle.defense_model = 41;
                castle.defense_action = 43;
                castle.defense_control_flags = 0;
                castle.defense_parent_slot = castle.source_entity_index;
                castle.defense_owner_entity_index = castle.owner_entity_index;
                castle.defense_id = castle.source_id_entity_index;
                castle.defense_position = castle.anchor_position;
                castle.child_chain_slots[1] = child_slot;
                castle.child_chain_models[1] = 41;
                castle.child_chain_active[1] = true;
                castle.defense_child_active = true;
                castle.build_state = 6;
                self.advance_castle_phase(castle_slot);
                true
            }
            5 if snapshot.build_state == 6 => {
                self.castle_entry_mut(castle_slot)
                    .expect("Castle remains installed")
                    .position
                    .z = terrain.ground_height(snapshot.position);
                self.advance_castle_phase(castle_slot);
                true
            }
            4 if snapshot.timer > 0 => {
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                if castle.timer == 1 {
                    // EndOfCastleProjectile tests bit 0x10 of control byte 2;
                    // while set it holds the timer at one without grounding.
                    if castle.control_flags & 0x0010_0000 == 0 {
                        castle.timer = 0;
                        castle.action = 5;
                        castle.build_state = 3;
                    }
                } else {
                    castle.timer = castle.timer.wrapping_sub(1);
                    castle.position.z = terrain.ground_height(castle.position);
                }
                castle.source_word_30 = castle.timer;
                self.advance_castle_phase(castle_slot);
                true
            }
            4 => {
                let source_phase = snapshot.phase;
                if snapshot.life >= 0 && snapshot.pending_attacker_entity_index != 0 {
                    let _ = self.resolve_damage(castle_slot);
                }
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                if castle.life < 0 {
                    castle.action = 6;
                } else {
                    // sub_609E0 consumes word80 independently of word7c,
                    // after damage, and leaves word7c intact.
                    if castle.source_word_80 == castle.source_id_entity_index {
                        castle.source_word_80 = 0;
                        if castle.level < 7 {
                            castle.control_flags |= 0x40;
                            castle.upgrade_holder_clear_pending = true;
                        }
                    }
                    if castle.control_flags & 0x40 != 0 {
                        castle.action = 5;
                        castle.build_state = 0;
                        castle.source_word_2e = 0;
                    }
                }
                // The action transition does not skip the current callback's
                // grounding or even-phase economy maintenance.
                castle.position.z = terrain.ground_height(castle.position);
                if source_phase & 1 != 0 {
                    self.advance_castle_phase(castle_slot);
                    return true;
                }
                self.release_castle_excess_mana(castle_slot, terrain, reset_free_slots);
                // EndOfCastleProjectile refreshes the current stage's BUILD
                // footprint before defender maintenance and sphere collection.
                let (shift_pitch, shift_roll) = castle_shift_axes(snapshot.level);
                if let Some(castle) = self.castle_entry_mut(castle_slot) {
                    castle.shift_pitch = shift_pitch;
                    castle.shift_roll = shift_roll;
                    castle.shift_yaw = -8_192;
                    castle.shift_fov = 0x4000;
                }
                if let Some(snapshot) = self.castle_at(castle_slot).copied() {
                    self.maintain_castle_defenders_with_consumer(snapshot, terrain, consumer);
                }
                let Some(castle) = self.castle_entry(castle_slot).copied() else {
                    self.advance_castle_phase(castle_slot);
                    return false;
                };
                if castle.mana >= castle.mana_capacity {
                    self.advance_castle_phase(castle_slot);
                    return true;
                }
                // The class-10 mana list is rebuilt in numeric slot order at
                // the source prepass; a same-pass birth is not linked into it.
                let Some(sphere) = consumer.mana_rows(self).into_iter().find(|sphere| {
                    sphere.player_entity_index == castle.source_id_entity_index
                        && castle_sphere_overlap(&castle, sphere)
                }) else {
                    self.advance_castle_phase(castle_slot);
                    return true;
                };
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.mana = castle.mana.wrapping_add(sphere.mana);
                let carrier_id = u32::from(castle.source_entity_index);
                consumer.hide_mana_source(self, sphere.source_slot);
                self.events.push(EconomyEvent::ManaSphereCollected {
                    sphere_id: u32::from(sphere.source_slot),
                    carrier_id,
                    mana: sphere.mana,
                });
                self.advance_castle_phase(castle_slot);
                true
            }
            6 => {
                // `sub_5FCA0` gates the whole teardown on
                // `sub_4A810_get_0x35plus()`: with no free arena slot the
                // source only changes action back to 4, leaving stage,
                // terrain, and economy state untouched.
                if self.slots.free_slots.is_empty() {
                    if let Some(castle) = self.castle_entry_mut(castle_slot) {
                        castle.action = 4;
                    }
                    // `ApplyEvents_498A0` advances byte 0x3E after
                    // `sub_5FCA0`, including this no-free callback path.
                    self.advance_castle_phase(castle_slot);
                    return true;
                }
                // Keep the source order: reduce capacity and release
                // overflow before the destruction sound and stage terrain
                // removal (`sub_605E0` -> `sub_5FD00` -> `RemoveCastleStage`).
                self.prepare_castle_stage_destruction(castle_slot, terrain, reset_free_slots);
                if snapshot.level > 0 {
                    // The source sentinel carries the *old* Castle level in
                    // byte 0x46; index that DATA_BUILD record rather than
                    // always reusing stage one's footprint.
                    if let Some(footprint) =
                        self.castle_stage_footprints.get(&snapshot.level).cloned()
                    {
                        // `sub_605E0` copies the Castle `axis_0x9A` into the
                        // player entity before `RemoveCastleStage_385C0`.
                        // That is the construction anchor, not the snapped
                        // root position used by map linking.
                        let center_x =
                            snapshot.anchor_position.x.wrapping_add(128).to_be_bytes()[0];
                        let center_y =
                            snapshot.anchor_position.y.wrapping_add(128).to_be_bytes()[0];
                        let start_x = center_x.wrapping_sub(footprint.width / 2);
                        let start_y = center_y.wrapping_sub(footprint.height / 2);
                        // `sub_605E0` repurposes entity[0] as the stage-removal
                        // sentinel. `RemoveCastleStage_385C0` advances that
                        // row's rand_0x14; the Castle root RNG was consumed
                        // only by the preceding `sub_5FD00` overflow path.
                        self.sentinel_rng = remove_castle_stage(
                            &mut terrain.planes,
                            start_x,
                            start_y,
                            &footprint,
                            terrain.map_type,
                            &mut terrain.terrain_rng,
                            self.sentinel_rng,
                        );
                    }
                }
                // `sub_613D0` retires only the old controller chain.  The
                // source-owned defender and model-15 arrays are consumed by
                // the following `sub_5FF50` maintenance, so parent identity
                // is deliberately not a teardown release criterion.
                self.retire_castle_controller_chain(snapshot.source_entity_index);
                let next_level = snapshot.level.saturating_sub(1);
                let (base_life, stage_mana_capacity) = castle_stage_stats(next_level);
                let stage_coefficient = self
                    .castle_stage_coefficient_for_owner(snapshot.owner_entity_index, next_level);
                let stage_life =
                    i32::try_from((i64::from(base_life) * i64::from(stage_coefficient)) >> 8)
                        .unwrap_or(if base_life >= 0 { i32::MAX } else { i32::MIN });
                let (shift_pitch, shift_roll) = castle_shift_axes(next_level);
                let recovered_life = if next_level == 0 {
                    // sub_60780 receives number1=0 for stage zero and
                    // consequently leaves both life fields unchanged.
                    snapshot.life
                } else {
                    let deficit = if snapshot.life < 0 {
                        snapshot.life.saturating_neg().min(stage_life / 2)
                    } else {
                        0
                    };
                    stage_life.saturating_sub(deficit)
                };
                let remaining_mana = self
                    .castle_entry(castle_slot)
                    .map(|castle| castle.mana)
                    .unwrap_or_default();
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.build_state = 0;
                castle.level = next_level;
                castle.life = recovered_life;
                castle.max_life = if next_level == 0 {
                    snapshot.max_life
                } else {
                    stage_life
                };
                castle.mana = remaining_mana;
                castle.mana_capacity = stage_mana_capacity;
                castle.construction_slot = 0;
                castle.defense_slot = 0;
                castle.construction_model = 0;
                castle.construction_action = 0;
                castle.construction_control_flags = 0;
                castle.construction_parent_slot = 0;
                castle.construction_owner_entity_index = 0;
                castle.construction_id = 0;
                castle.construction_position = Position::default();
                castle.defense_model = 0;
                castle.defense_action = 0;
                castle.defense_control_flags = 0;
                castle.defense_parent_slot = 0;
                castle.defense_owner_entity_index = 0;
                castle.defense_id = 0;
                castle.defense_position = Position::default();
                castle.child_chain_slots = [0; 2];
                castle.child_chain_models = [0; 2];
                castle.child_chain_active = [false; 2];
                castle.controller_chain_slots = [0; 8];
                castle.controller_chain_count = 0;
                castle.controller_chain_head = 0;
                castle.controller_chain_tail = 0;
                castle.shift_pitch = shift_pitch;
                castle.shift_roll = shift_roll;
                castle.shift_yaw = -8_192;
                castle.shift_fov = 0x4000;
                // `sub_605E0` leaves the source auxiliary array intact;
                // `sub_5FF50` only walks the lower stage bound, so tail rows
                // remain source-owned even when the Castle downgrades.
                castle.auxiliary_slots = snapshot.auxiliary_slots;
                castle.auxiliary_count = snapshot.auxiliary_count;
                castle.auxiliary_cooldown = snapshot.auxiliary_cooldown;
                castle.auxiliary_positions = snapshot.auxiliary_positions;
                castle.auxiliary_yaws = snapshot.auxiliary_yaws;
                castle.auxiliary_rolls = snapshot.auxiliary_rolls;
                castle.auxiliary_player_entity_indices = snapshot.auxiliary_player_entity_indices;
                castle.construction_child_active = false;
                castle.defense_child_active = false;
                let destroyed_slot = castle.source_entity_index;
                let killer = castle.killer_entity_index;
                let castle_level = castle.level;
                let owner = castle.owner_entity_index;
                if castle_level == 0 {
                    let final_castle = *castle;
                    consumer.final_loss(self, final_castle);
                }
                self.events.push(EconomyEvent::CastleStageDestroyed {
                    source_entity_index: destroyed_slot,
                    previous_level: snapshot.level,
                    next_level,
                });
                if castle_level == 0 {
                    if self
                        .castle_links
                        .get(&owner)
                        .is_some_and(|link| link.1 == destroyed_slot)
                    {
                        self.castle_links.remove(&owner);
                    }
                    if owner == self.local_player_entity_index {
                        self.player_castle_entity_index = 0;
                        self.player_castle_stage = 0;
                        self.player_castle_aux_flags = 0;
                        if self.player_model == 1 && self.player_terrain_flags & 4 != 0 {
                            self.player_spell_slot_2 = 0;
                            self.player_spell_holder_action = 0;
                        }
                    }
                    self.castle_entry_mut(castle_slot)
                        .expect("Castle remains installed during final-loss callback")
                        .active = false;
                    self.events.push(EconomyEvent::CastleDestroyed {
                        source_entity_index: destroyed_slot,
                        killer_entity_index: killer,
                    });
                } else if owner == self.local_player_entity_index {
                    self.player_castle_stage = castle_level;
                    self.player_castle_aux_flags = 0;
                }
                // `sub_5F890(a1, 1)` copies the holder's own max counter;
                // it is not derived from the Castle stage number.  The final
                // non-player path calls `sub_5F890(a1, 0)` and clears it,
                // while a model-1 player on terrain flag 4 disables the
                // holder relation entirely.
                if owner == self.local_player_entity_index && self.player_spell_slot_2 != 0 {
                    if next_level > 0 {
                        self.player_spell_holder_action =
                            self.player_spell_holder_max_action.saturating_sub(1);
                    } else {
                        self.player_spell_holder_action = 0;
                    }
                }
                if next_level > 0 {
                    let downgraded = *self
                        .castle_entry(castle_slot)
                        .expect("Castle remains installed");
                    self.spawn_castle_controller_chain(downgraded, next_level, terrain);
                }
                // sub_5FCA0 resumes only after sub_605E0 and its final-loss
                // owner operation have completed.
                if let Some(castle) = self.castle_entry_mut(castle_slot) {
                    castle.action = 4;
                }
                // `sub_5FCA0` performs a second overflow release and then
                // runs `sub_5FF50` after `sub_605E0` has rebuilt the lower
                // stage. Allocation failure here must not roll back the
                // already-committed stage transition.
                // Releasing mana can rebuild the free arena and reclaim the
                // hidden root. Keep its collector relations for this update.
                let retired_castle = self
                    .castle_entry(castle_slot)
                    .copied()
                    .filter(|castle| !castle.active);
                self.release_castle_excess_mana(castle_slot, terrain, reset_free_slots);
                if let Some(snapshot) =
                    retired_castle.or_else(|| self.castle_at(castle_slot).copied())
                {
                    self.maintain_castle_defenders_with_consumer(snapshot, terrain, consumer);
                }
                if let Some(castle) = self.castle_entry_mut(castle_slot) {
                    // `sub_5FCA0` clears word-0x2E and leaves word-0x30 at
                    // the post-downgrade timer sentinel 5.
                    castle.source_word_2e = 0;
                    castle.source_word_30 = 5;
                    castle.timer = 5;
                }
                if let Some(castle) = self
                    .castle_entry(castle_slot)
                    .copied()
                    .filter(|castle| !castle.active)
                {
                    self.map_chains
                        .sync_entity(RenderableMapSeed {
                            entity_index: castle.source_entity_index,
                            active: false,
                            x: castle.position.x,
                            y: castle.position.y,
                        })
                        .expect("Castle root source slot fits the map chain");
                }
                self.advance_castle_phase(castle_slot);
                true
            }
            _ => {
                // The outer source entity dispatcher advances byte 0x3E
                // after every action call, including unhandled actions.
                self.advance_castle_phase(castle_slot);
                false
            }
        }
    }
}
