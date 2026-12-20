//! Castle collectors, defensive relations and excess-mana release.

use crate::native_world::*;

/// Current fixed-address payload read by `AddBallon_60AB0`. This is a
/// callback-local view, not a generation-bound target handle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CastleCollectorTarget {
    pub(crate) source_slot: u16,
    pub(crate) source_class: u8,
    pub(crate) source_model: u8,
    pub(crate) position: Position,
    pub(crate) player_entity_index: u16,
    pub(crate) mana: i32,
    pub(crate) source_dword_10: i32,
    pub(crate) collision_yaw: i16,
    pub(crate) collision_pitch: i16,
    pub(crate) collision_roll: i16,
    pub(crate) collision_fov: i16,
}

pub(crate) trait CastleCollectorConsumer {
    fn read(&self, economy: &WorldObjectState, slot: u16) -> Option<CastleCollectorTarget>;
    fn set_attraction(
        &mut self,
        economy: &mut WorldObjectState,
        slot: u16,
        in_range: bool,
        holder: u16,
    );
    fn add_mana(&mut self, economy: &mut WorldObjectState, slot: u16, delta: i32);
    fn hide(&mut self, economy: &mut WorldObjectState, slot: u16);
    fn record_damage(&mut self);
}

pub(super) fn castle_collector_target_overlap(
    defender: Position,
    target: &CastleCollectorTarget,
) -> bool {
    let dx = i32::from(target.position.x.wrapping_sub(defender.x).cast_signed());
    let dy = i32::from(target.position.y.wrapping_sub(defender.y).cast_signed());
    let dz = i32::from(target.position.z) + i32::from(target.collision_yaw)
        - i32::from(defender.z)
        - i32::from(CASTLE_DEFENDER_COLLISION_VERTICAL_OFFSET);
    dx.abs()
        < i32::from(target.collision_pitch) + i32::from(CASTLE_DEFENDER_COLLISION_HALF_WIDTH)
        && dy.abs()
            < i32::from(target.collision_roll)
                + i32::from(CASTLE_DEFENDER_COLLISION_HALF_WIDTH)
        && dz.abs()
            < i32::from(target.collision_fov)
                + i32::from(CASTLE_DEFENDER_COLLISION_VERTICAL_OFFSET)
}

impl WorldObjectState {
    /// Select the former Cave speed rule while replaying a recorded prefix.
    /// Switching rules does not mutate live collector state.
    pub(crate) fn set_historical_collector_cave_speed(&mut self, historical: bool) {
        self.historical_collector_cave_speed = historical;
    }

    pub(crate) fn step_castle_defender_slot_with_consumer(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        consumer: &mut dyn CastleCollectorConsumer,
    ) -> bool {
        let Some(child_index) = self.castle_children.iter().position(|child| {
            child.active
                && child.source_entity_index == source_slot
                && child.source_class == 3
                && child.model == 3
                && child.action == 9
        }) else {
            return false;
        };
        let child_snapshot = self.castle_children[child_index];
        if child_snapshot.target_sphere_slot == 0 {
            // Source skips the movement and terrain-settle body for the null
            // sentinel, but still executes sub_60EA0's damage tail.
            self.finish_castle_defender_source_damage(child_index, consumer);
            return true;
        }
        let Some(target) = consumer.read(self, child_snapshot.target_sphere_slot) else {
            // A malformed address must not erase the actual source relation.
            self.finish_castle_defender_source_damage(child_index, consumer);
            return true;
        };
        let mut predicted = child_snapshot.position;
        let mut yaw = child_snapshot.yaw as i16;
        if target.source_class == 3 {
            yaw = i16::try_from(heading_for_positions(predicted, target.position))
                .expect("Castle defender heading fits");
            let distance = wrapping_target_distance(predicted, target.position);
            let threshold =
                i32::from(child_snapshot.speed).wrapping_mul(target.source_dword_10) as u32;
            if distance <= threshold {
                // NewEvent_4A050 binds the holder's str_160 word_0xc to zero
                // for the default event profile.  This is the exact source
                // altitude gate before the class-3 mana transfer.
                let ground = terrain.ground_height(predicted);
                // `sub_4ABA0` binds `str_D7BD6[68].word_160_0xc_12` to 512;
                // the source compares the holder's predicted Z against that
                // terrain-relative upper bound, not against the ground
                // plane itself.
                if predicted.z <= ground.saturating_add(512) && target.source_dword_10 > 0 {
                    // The source snaps the holder's predicted axis to the
                    // class-3 target position; the target Castle itself does
                    // not move. Its mana receives the holder payload.
                    predicted.x = target.position.x;
                    predicted.y = target.position.y;
                    consumer.add_mana(self, target.source_slot, child_snapshot.mana);
                    let child = &mut self.castle_children[child_index];
                    child.mana = 0;
                    child.player_entity_index = child.id_entity_index;
                    child.life = child.max_life;
                    if target.source_model == 2 {
                        self.events.push(EconomyEvent::CastleDefenderArrived {
                            defender_slot: source_slot,
                            castle_id: target.source_slot,
                            mana: child_snapshot.mana,
                        });
                    }
                }
            } else {
                crate::move_entity(&mut predicted, yaw, 0, child_snapshot.speed);
            }
        } else if target.source_class == 10 {
            // Source `AddBallon_60AB0` uses the defender's raw id relation for
            // the owner gate.  This is `source_id_entity_index`, not the
            // Castle's presentation/owner field.
            yaw = i16::try_from(heading_for_positions(predicted, target.position))
                .expect("mana-sphere defender heading fits");
            let distance = wrapping_target_distance(predicted, target.position);
            let attraction_limit = if terrain.map_type == MapType::Cave {
                2_048
            } else {
                1_024
            };
            // `AddBallon_60AB0` jumps directly to LABEL_20 when the sphere's
            // raw player relation does not match the holder id.  That path
            // still runs the shared settle tail, but it does not perform the
            // target-distance snap or `MoveEntity` step.
            let relation_matches = target.player_entity_index == child_snapshot.id_entity_index;
            if relation_matches {
                if distance > attraction_limit {
                    // The source clears byte-0 bit 0x40 when the target is
                    // outside the Day/Cave attraction range, then continues
                    // through the normal movement/settle tail.
                    consumer.set_attraction(self, target.source_slot, false, source_slot);
                } else {
                    consumer.set_attraction(self, target.source_slot, true, source_slot);
                    if castle_collector_target_overlap(predicted, &target) {
                        let child = &mut self.castle_children[child_index];
                        child.mana = child.mana.wrapping_add(target.mana);
                        child.player_entity_index = target.player_entity_index;
                        child.life = child.max_life;
                        child.target_sphere_slot = 0;
                        consumer.hide(self, target.source_slot);
                        if target.source_model == 39 {
                            self.events
                                .push(EconomyEvent::CastleDefenderCollectedSphere {
                                    defender_slot: source_slot,
                                    sphere_id: u32::from(target.source_slot),
                                    mana: target.mana,
                                });
                        }
                    }
                }
                if distance <= u32::from(child_snapshot.speed.unsigned_abs()) {
                    predicted.x = target.position.x;
                    predicted.y = target.position.y;
                } else {
                    crate::move_entity(&mut predicted, yaw, 0, child_snapshot.speed);
                }
            }
        } else {
            // The physical target can be a freed or reused non-class3/10
            // row. Source still turns and moves toward its retained pose.
            yaw = i16::try_from(heading_for_positions(predicted, target.position))
                .expect("Castle defender heading fits");
            crate::move_entity(&mut predicted, yaw, 0, child_snapshot.speed);
        }

        let mut cave_control_flags = child_snapshot.control_flags;
        let mut cave_speed = child_snapshot.speed;
        let mut cave_collision_cooldown = child_snapshot.cave_collision_cooldown;
        let mut cave_sound = false;
        let ground = terrain.ground_height(predicted);
        if terrain.map_type == MapType::Cave {
            // Pinned remc2 `sub_60D50` (EventsFunctions.cpp:61920-61976):
            // a Cave holder is blocked by the map angle bit 8 or by the
            // strict `sub_11E70` ceiling test.  The latter is
            // `fov + ground + str_D7BD6[68].word_0xc (512) > ceiling`.
            let tile = crate::Tile {
                x: predicted.x.to_be_bytes()[0],
                y: predicted.y.to_be_bytes()[0],
            };
            let angle_blocked = terrain.angle_flags(tile) & 8 != 0;
            let ceiling_blocked = terrain.ceiling_height(predicted).is_some_and(|ceiling| {
                i32::from(CASTLE_DEFENDER_CAVE_FOV) + i32::from(ground) + 512
                    > i32::from(ceiling)
            });
            let blocked = angle_blocked || ceiling_blocked;
            let was_blocked = cave_control_flags & 1 != 0;
            cave_collision_cooldown = cave_collision_cooldown.saturating_sub(1);
            // sub_60D50 selects the next speed from the entry flag, before
            // changing it. The recorded legacy rule used the opposite of the
            // newly computed blocked state instead.
            let use_obstructed_entry_speed = if self.historical_collector_cave_speed {
                !blocked
            } else {
                was_blocked
            };
            cave_speed = if use_obstructed_entry_speed {
                CASTLE_DEFENDER_CAVE_OBSTRUCTED_ENTRY_SPEED
            } else {
                CASTLE_DEFENDER_CAVE_CLEAR_ENTRY_SPEED
            };
            if blocked {
                cave_control_flags |= 1;
            } else {
                cave_control_flags &= !1;
            }
            if blocked != was_blocked && cave_collision_cooldown == 0 {
                cave_sound = true;
                cave_collision_cooldown = CASTLE_DEFENDER_CAVE_SOUND_COOLDOWN;
            }

            // Exact `sub_580E0(a1, ground, word_c=512, word_a=1536,
            // word_e=-16)` order.  The source helper ignores its fourth
            // argument and uses a signed 16-bit comparison for the settle
            // branch, so the resulting floor is ground + 512.
            if predicted.z > ground {
                predicted.z = predicted.z.wrapping_add(CASTLE_DEFENDER_SETTLE_STEP);
            }
            if i32::from(predicted.z)
                <= i32::from(ground) + i32::from(CASTLE_DEFENDER_FLOOR_CLEARANCE)
            {
                predicted.z = ground.saturating_add(CASTLE_DEFENDER_FLOOR_CLEARANCE);
            }
            if !blocked {
                if let Some(ceiling) = terrain.ceiling_height(predicted) {
                    let cap = ceiling.saturating_sub(CASTLE_DEFENDER_CAVE_FOV);
                    if predicted.z > cap {
                        predicted.z = cap;
                    }
                }
            }
        } else {
            // `sub_4ABA0` binds every Castle defender to descriptor 68.
            // `AddBallon_60AB0` forwards that descriptor's c=512 and e=-16
            // words to `sub_580E0` on non-Cave maps.
            if predicted.z > ground {
                predicted.z = predicted.z.wrapping_add(CASTLE_DEFENDER_SETTLE_STEP);
            }
            if i32::from(predicted.z)
                <= i32::from(ground) + i32::from(CASTLE_DEFENDER_FLOOR_CLEARANCE)
            {
                predicted.z = ground.saturating_add(CASTLE_DEFENDER_FLOOR_CLEARANCE);
            }
        }
        let child = &mut self.castle_children[child_index];
        child.position = predicted;
        child.yaw = yaw as u16;
        let child = &mut self.castle_children[child_index];
        child.control_flags = cave_control_flags;
        child.speed = cave_speed;
        child.cave_collision_cooldown = cave_collision_cooldown;
        if cave_sound {
            self.events
                .push(EconomyEvent::CastleDefenderCaveSound {
                    defender_slot: source_slot,
                    sound_id: CASTLE_DEFENDER_CAVE_SOUND,
                });
        }
        self.finish_castle_defender_source_damage(child_index, consumer);
        let child = self.castle_children[child_index];
        self.sync_castle_child_map(child);
        self.refresh_owner_mana_rows();
        true
    }

    pub(crate) fn finish_castle_defender_source_damage(
        &mut self,
        child_index: usize,
        consumer: &mut dyn CastleCollectorConsumer,
    ) {
        let child = &mut self.castle_children[child_index];
        if child.life < 0 || child.pending_attacker_entity_index == 0 {
            return;
        }
        let attacker = child.pending_attacker_entity_index;
        let damage = child.pending_damage;
        child.life = child.life.wrapping_sub(damage);
        consumer.record_damage();
        let lethal = child.life < 0;
        if lethal {
            child.killer_entity_index = attacker;
        } else {
            child.pending_attacker_entity_index = 0;
        }
        self.events.push(EconomyEvent::DamageApplied {
            target_entity_index: child.source_entity_index,
            attacker_entity_index: attacker,
            damage,
            lethal,
        });
    }

    pub(crate) fn select_castle_defender_sphere_with_consumer(
        &self,
        holder_position: Position,
        holder_id_entity_index: u16,
        exclude_one: u16,
        exclude_two: u16,
        consumer: &dyn crate::native_world::player_spell_state::CastleSourceConsumer,
    ) -> Option<u16> {
        let mut best = None;
        let mut best_distance = u32::MAX;
        for sphere in consumer.mana_rows(self) {
            if sphere.player_entity_index != holder_id_entity_index
                || sphere.control_flags & MANA_SPHERE_TARGET_SUPPRESSION_BIT != 0
                || sphere.source_slot == exclude_one
                || sphere.source_slot == exclude_two
            {
                continue;
            }
            let distance = wrapping_source_distance_3d(holder_position, sphere.position);
            if distance < best_distance {
                best_distance = distance;
                best = Some(sphere.source_slot);
            }
        }
        best
    }

    /// Bounded projection of `sub_5FD00`: release only the mana that exceeds
    /// the owner's stage capacity (or all mana for a zero-stage Castle),
    /// preserving source order and the source's per-iteration share update.
    /// The source's subsequent `sub_5FF50` controller walk is represented by
    /// the existing ordered sphere/child vectors; no synthetic child is
    /// allocated here.
    pub(crate) fn release_castle_excess_mana(
        &mut self,
        castle_slot: u16,
        terrain: &SessionTerrain,
        reset_free_slots: &[u16],
    ) {
        let Some(castle) = self.castle_entry(castle_slot).copied() else {
            return;
        };
        let release = if castle.level == 0 {
            castle.mana
        } else if self
            .owner_mana_aggregate(castle.source_id_entity_index)
            .saturating_add(castle.mana)
            > castle.mana_capacity
        {
            // `sub_5FD00` tests the Castle owner's dword-0x13C aggregate plus
            // the Castle payload, but its local release amount is the
            // Castle's payload minus maxMana (not the aggregate total).
            castle.mana.saturating_sub(castle.mana_capacity)
        } else {
            0
        };
        if release <= 0 {
            return;
        }
        let fraction = (release / 1_000).clamp(1, 32);
        if self.slots.free_slots.is_empty() {
            self.rebuild_free_arena(reset_free_slots);
        }
        let sphere_count =
            fraction.min(i32::try_from(self.slots.free_slots.len()).unwrap_or(i32::MAX));
        if sphere_count == 0 {
            return;
        }
        // `sub_5FD00` starts with the quotient from the committed allocation
        // count. It subtracts that share from its remaining local payload and
        // only then lowers the share for a later iteration; it does not give
        // the final sphere an exact-remainder top-up.
        let mut share = release / sphere_count;
        let mut remaining = release;
        let mut source_rng = self
            .source_rng
            .get(&castle_slot)
            .copied()
            .unwrap_or_else(|| self.new_event_rng(castle_slot));
        let mut released: i32 = 0;
        for _ in 0..sphere_count {
            let Some(sphere_slot) = self.allocate_slot() else {
                break;
            };
            let sphere_seed = self.new_event_rng(sphere_slot);
            let sphere_rng = next_rng16(sphere_seed);
            source_rng = next_rng16(source_rng);
            let radius =
                i16::try_from(source_rng % 0x1400 + 3_840).expect("Castle sphere radius fits i16");
            source_rng = next_rng16(source_rng);
            let yaw = i16::try_from(source_rng & 0x07ff).expect("Castle sphere yaw fits i16");
            let mut sphere_position = castle.position;
            crate::move_entity(&mut sphere_position, yaw, 0, radius);
            let ground = terrain.ground_height(castle.position);
            let height_above_ground = i32::from(castle.position.z) - i32::from(ground);
            let vertical_velocity = mana_sphere_vertical_velocity(height_above_ground);
            let sphere_mana = share;
            remaining = remaining.saturating_sub(sphere_mana);
            released = released.saturating_add(sphere_mana);
            if remaining < share {
                share = remaining;
            }
            let sphere = ManaSphere {
                id: u32::from(sphere_slot),
                source_entity_index: sphere_slot,
                action: 41,
                entity_rng: sphere_rng,
                position: sphere_position,
                velocity_x: 0,
                velocity_y: 0,
                vertical_velocity,
                yaw: 0,
                roll: 0,
                actual_speed: (sphere_rng % 0x30 + 16) as i16,
                max_life: 300,
                life: 300,
                mana: sphere_mana,
                particle_index: 53,
                collision_yaw: 28,
                collision_pitch: 28,
                collision_roll: 28,
                collision_fov: 28,
                owner_entity_index: castle.owner_entity_index,
                // `sub_5FD00` writes the Castle root's raw id relation, not
                // the separate presentation owner field.  The defender's
                // `sub_5F810` gate compares against this same id.
                player_entity_index: castle.source_id_entity_index,
                incoming_owner_entity_index: 0,
                incoming_possession_payload: 0,
                ordinary_damage_payload: 0,
                ordinary_damage_owner: 0,
                attraction_source_entity_index: 0,
                attraction_step: 0,
                attraction_distance_high: 0,
                assigned_carrier_id: 0,
                assigned_defender_slot: 0,
                control_flags: 8,
                phase: sphere_slot as u8,
                active: true,
                pending_delete: false,
            };
            self.spheres.push(sphere);
            // `sub_5FD00` finishes the NewEvent row with
            // `CopyEntityPosition_57CF0`, which keeps the rebuilt overflow
            // sphere visible to the source map walk used by the next Castle
            // pass.  The allocator retry may reuse an inactive typed row, so
            // relink it after the source position is committed rather than
            // relying on the stale row's prior topology.
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: sphere_slot,
                    active: true,
                    x: sphere_position.x,
                    y: sphere_position.y,
                })
                .expect("Castle overflow sphere source slot fits the map chain");
            self.refresh_owner_mana_rows();
            self.events.push(EconomyEvent::ManaSphereSpawned {
                sphere_id: sphere.id,
                source_entity_index: castle_slot,
                mana: sphere_mana,
            });
        }
        self.source_rng.insert(castle_slot, source_rng);
        if released != 0 {
            if let Some(castle) = self.castle_entry_mut(castle_slot) {
                castle.mana = castle.mana.wrapping_sub(released);
            }
        }
    }

    /// Apply the `sub_5FF50` holder-side `TransformEntityToManaSphere(false)`
    /// branch. The source advances the dying holder RNG once only when it has
    /// mana, creates one ordinary death-transform sphere, and clears the raw
    /// player relation only on that positive-mana path. A zero-mana holder
    /// retains the raw relation while hidden, and leaves the disabled source
    /// row for the next `UpdateEntities_57730` reclaim boundary.
    pub(crate) fn retire_castle_defender_to_mana(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(child) = self
            .castle_children
            .iter()
            .find(|child| {
                child.active
                    && child.source_entity_index == source_slot
                    && child.source_class == 3
                    && child.model == 3
                    && child.action == 9
                    && child.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            })
            .copied()
        else {
            return false;
        };
        let source_rng_after_death = if child.mana > 0 {
            next_rng16(child.entity_rng)
        } else {
            child.entity_rng
        };
        if child.mana > 0 {
            let _ = self.spawn_mana_spheres_from_death(
                source_slot,
                child.position,
                child.yaw.cast_signed(),
                source_rng_after_death,
                child.mana,
                child.player_entity_index,
                false,
                terrain,
            );
        }
        if let Some(installed) = self
            .castle_children
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == source_slot)
        {
            installed.entity_rng = source_rng_after_death;
            if child.mana > 0 {
                installed.player_entity_index = 0;
            }
            installed.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        }
        self.refresh_owner_mana_rows();
        true
    }

    pub(crate) fn maintain_castle_defenders_with_consumer(
        &mut self,
        snapshot: CastleState,
        terrain: &SessionTerrain,
        consumer: &dyn crate::native_world::player_spell_state::CastleSourceConsumer,
    ) {
        let castle_slot = snapshot.source_entity_index;
        let target = usize::from(castle_defender_count(snapshot.level));
        // `sub_5FF50` trusts the player's array_0x3C_60 relation slots. It
        // does not discover holders by parentId, and NewEvent leaves that
        // field zero for class-3/model-3 rows. Keep the relation array as the
        // authority so a stale or wrong slot cannot release an unrelated
        // live child merely because it shares a synthetic parent.
        let mut defender_slots = snapshot.defender_slots;
        // sub_5FF50 follows the other holders' current word96 relations.
        // The Castle's observation cache can lag a holder that has just
        // collected a sphere and cleared its own relation.
        let mut defender_targets = snapshot.defender_target_spheres;
        if !self.historical_castle_economy {
            for (index, &slot) in defender_slots.iter().enumerate() {
                if slot == 0 {
                    defender_targets[index] = 0;
                } else if let Some(child) = self.castle_children.iter().find(|child| {
                    child.active && child.source_entity_index == slot
                }) {
                    defender_targets[index] = child.target_sphere_slot;
                }
            }
        }
        let mut defenders = Vec::with_capacity(target);
        for index in 0..target {
            let related_slot = defender_slots[index];
            let related_child = (related_slot != 0)
                .then(|| {
                    self.castle_children
                        .iter()
                        .find(|child| {
                            child.active
                                && child.source_entity_index == related_slot
                                && child.source_class == 3
                                && child.model == 3
                                && child.action == 9
                                && child.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
                        })
                        .copied()
                })
                .flatten();
            if let Some(child) = related_child {
                if child.life < 0 {
                    // `sub_5FF50` transforms a valid dead holder and clears
                    // this relation, but does not allocate a replacement in
                    // the same indexed visit.
                    self.retire_castle_defender_to_mana(related_slot, terrain);
                    defender_slots[index] = 0;
                    continue;
                }
                defenders.push(related_slot);
                continue;
            }
            if let Some(slot) = self.allocate_slot() {
                let child = CastleChild {
                    source_entity_index: slot,
                    entity_rng: self.new_event_rng(slot),
                    id_entity_index: snapshot.source_id_entity_index,
                    source_class: 3,
                    parent_entity_index: 0,
                    owner_entity_index: snapshot.owner_entity_index,
                    player_entity_index: snapshot.source_id_entity_index,
                    position: snapshot.position,
                    axis_position: Position::default(),
                    model: 3,
                    action: 9,
                    mana: 0,
                    max_mana: CASTLE_DEFENDER_MAX_MANA,
                    life: CASTLE_DEFENDER_MAX_LIFE,
                    max_life: CASTLE_DEFENDER_MAX_LIFE,
                    speed: CASTLE_DEFENDER_SPEED,
                    target_sphere_slot: 0,
                    pending_damage: 0,
                    pending_attacker_entity_index: 0,
                    damage_attacker_entity_index: 0,
                    killer_entity_index: 0,
                    source_byte_3e: snapshot.phase,
                    source_byte_39: 0,
                    source_byte_3b: 0,
                    cave_collision_cooldown: 0,
                    source_dword_10: 0,
                    source_word_2e: 0,
                    construction_target_height: 0,
                    source_subspell_index: 0,
                    yaw: 0,
                    roll: 0,
                    // sub_4ABA0's class-3/model-3 constructor selects the
                    // balloon particle before sub_5FF50 applies owner color.
                    visual_index: crate::world::mana::MANA_CARRIER_RENDER_INDEX,
                    // NewEvent_4A050 starts with collision bit 8, and
                    // AddEventToMap_57D70 sets linked-map bit 4. Enemy-owned
                    // projectiles can only hit this collector when bit 8
                    // survives the class-3/model-3 constructor.
                    control_flags: 0xC,
                    chain_previous_slot: 0,
                    chain_next_slot: 0,
                    source_byte_43: 0,
                    source_word_4a: 0,
                    active: true,
                };
                self.sync_castle_child_map(child);
                self.castle_children.push(child);
                defender_slots[index] = slot;
                if !self.historical_castle_economy {
                    defender_targets[index] = 0;
                }
                defenders.push(slot);
            } else {
                defender_slots[index] = 0;
            }
        }
        // The source walks the unused array_0x3C entries and transforms valid
        // excess holders before clearing each relation. A wrong relation is
        // deliberately not freed here.
        for index in target..defender_slots.len() {
            let slot = defender_slots[index];
            if slot == 0 {
                continue;
            }
            let valid = self.castle_children.iter().any(|child| {
                child.active
                    && child.source_entity_index == slot
                    && child.source_class == 3
                    && child.model == 3
                    && child.action == 9
                    && child.control_flags & ENTITY_DRAW_DISABLED_BIT == 0
            });
            if valid {
                self.retire_castle_defender_to_mana(slot, terrain);
            }
            defender_slots[index] = 0;
        }
        if let Some(castle) = self
            .castle_entry_mut(castle_slot)
            .filter(|castle| castle.slot_generation == snapshot.slot_generation)
        {
            castle.defender_slots = defender_slots;
            castle.defender_count = defenders.len() as u8;
        }

        // `sub_5FF50` resets the owner's aggregate defender mana/max counters
        // and then arbitrates each holder's `word_0x96_150` target. A full
        // Castle first claims the holder; otherwise an eligible action-9
        // holder receives the typed `sub_5F810` model-39 chain selection.
        let mut defender_total_mana = 0_i32;
        let mut defender_total_max_mana = 0_i32;
        // `sub_60400` supplies fixed v21 for this source visit. Do not
        // compress the loop after a dead indexed holder is cleared: v21 also
        // gates every holder with the parent Castle phase, while the fixed
        // source index still owns the modulo-3 exclusion relations.
        let defender_target_count = target.min(defender_slots.len());
        for index in 0..defender_target_count {
            let slot = defender_slots[index];
            if slot == 0 {
                continue;
            }
            let Some(child) = self
                .castle_children
                .iter()
                .find(|child| child.source_entity_index == slot && child.active)
                .copied()
            else {
                continue;
            };
            // Source leaves word96 untouched when cadence/action/mana gates
            // fail; begin with the relation already installed on the child.
            let mut target_slot = child.target_sphere_slot;
            // `sub_5FF50` gates on the owner's class-10/model-45 aggregate
            // (`dword_0x13C_316`), not the defender total rebuilt below in
            // `dword_0x12E_302`. A full defender still falls through to the
            // Castle relation before the sphere selector is skipped.
            if self
                .owner_mana_aggregate(snapshot.source_id_entity_index)
                .saturating_add(snapshot.mana)
                >= snapshot.mana_capacity
            {
                target_slot = castle_slot;
            } else if snapshot.phase % u8::try_from(defender_target_count.max(1)).unwrap_or(1) == 0
                && child.action == 9
            {
                // Source installs the Castle relation before calling
                // `sub_5F810` or testing a full holder. A missing candidate
                // or a holder at max mana therefore remains pointed at the
                // Castle, not at a stale prior row.
                target_slot = castle_slot;
                if child.mana < child.max_mana {
                    let exclude_one = defender_targets[(index + 1) % 3];
                    let exclude_two = defender_targets[(index + 2) % 3];
                    if let Some(sphere_slot) = self.select_castle_defender_sphere_with_consumer(
                        child.position,
                        child.id_entity_index,
                        exclude_one,
                        exclude_two,
                        consumer,
                    ) {
                        target_slot = sphere_slot;
                    }
                }
            }
            if let Some(installed) = self
                .castle_children
                .iter_mut()
                .find(|installed| installed.source_entity_index == slot)
            {
                installed.target_sphere_slot = target_slot;
            }
            defender_targets[index] = target_slot;
            defender_total_mana = defender_total_mana.saturating_add(child.mana);
            defender_total_max_mana = defender_total_max_mana.saturating_add(child.max_mana);
        }
        if let Some(castle) = self
            .castle_entry_mut(castle_slot)
            .filter(|castle| castle.slot_generation == snapshot.slot_generation)
        {
            castle.defender_total_mana = defender_total_mana;
            castle.defender_total_max_mana = defender_total_max_mana;
            castle.defender_target_spheres = defender_targets;
        }

        // The source then walks `array_0x5C_92`, first decrementing the root
        // word-0x2C cooldown once per call.  Existing relations are valid
        // only for class 5/model 15 rows whose action is not the delete
        // sentinel 125; an invalid relation clears only the root slot and
        // restarts the 16-frame creation cooldown.
        if let Some(castle) = self
            .castle_entry_mut(castle_slot)
            .filter(|castle| castle.slot_generation == snapshot.slot_generation)
        {
            castle.auxiliary_cooldown = castle.auxiliary_cooldown.saturating_sub(1);
        }
        // `sub_60400` supplies the loop bound for `array_0x5C_92`; it is the
        // authored stage tail count, not the number of currently valid rows.
        // This matters when downgrading from a larger stage: source leaves
        // tail entries beyond the new bound untouched.
        let auxiliary_target = usize::from(castle_auxiliary_count(snapshot.level));
        let mut auxiliary_slots = snapshot.auxiliary_slots;
        let mut auxiliary_positions = snapshot.auxiliary_positions;
        let mut auxiliary_yaws = snapshot.auxiliary_yaws;
        let mut auxiliary_rolls = snapshot.auxiliary_rolls;
        let mut auxiliary_players = snapshot.auxiliary_player_entity_indices;
        let mut cooldown = self
            .castle_entry(castle_slot)
            .filter(|castle| castle.slot_generation == snapshot.slot_generation)
            .map(|castle| castle.auxiliary_cooldown)
            .unwrap_or_default();
        for index in 0..auxiliary_target {
            let slot = auxiliary_slots[index];
            if slot == 0 {
                if cooldown == 0 {
                    if let Some(slot) = self.allocate_slot() {
                        let rng = self.new_event_rng(slot);
                        let mut child = creatures::creature_15::CastleDefenderState::construct(
                            slot,
                            self.slot_generation(slot),
                            rng,
                            snapshot.position,
                            &mut self.castle_auxiliary_constructor_phase,
                            creatures::creature_15::DefenderOrigin::Castle(castle_slot),
                        );
                        child.castle_owner =
                            Some(crate::campaign::source_arena::SourceEntityHandle {
                                source_slot: castle_slot,
                                generation: self.slot_generation(castle_slot),
                            });
                        child.bind_castle(snapshot.source_id_entity_index, terrain);
                        self.source_owner
                            .insert(slot, snapshot.source_id_entity_index);
                        self.source_rng.insert(slot, rng);
                        self.map_chains
                            .sync_entity(RenderableMapSeed {
                                entity_index: slot,
                                active: true,
                                x: child.position.x,
                                y: child.position.y,
                            })
                            .expect("Castle defender source slot fits map chain");
                        self.castle_defenders.push(child);
                        auxiliary_slots[index] = slot;
                        auxiliary_positions[index] = child.position;
                        auxiliary_yaws[index] = child.yaw;
                        auxiliary_rolls[index] = child.roll;
                        auxiliary_players[index] = child.player_entity_index;
                        cooldown = 16;
                    }
                }
                continue;
            }
            let valid = self.castle_defenders.iter().any(|child| {
                child.active && child.source_entity_index == slot && child.action != 125
            });
            if valid {
                continue;
            }

            // `sub_5FF50` clears the relation and cooldown only. It does not
            // release an unrelated live row merely because the relation is
            // stale or has the wrong class/model/action; ApplyEvents and the
            // next allocator episode own that row's eventual reclamation.
            auxiliary_slots[index] = 0;
            auxiliary_positions[index] = Position::default();
            auxiliary_yaws[index] = 0;
            auxiliary_rolls[index] = 0;
            auxiliary_players[index] = 0;

            cooldown = 16;
        }
        let auxiliary_count = auxiliary_target as u8;
        if let Some(castle) = self
            .castle_entry_mut(castle_slot)
            .filter(|castle| castle.slot_generation == snapshot.slot_generation)
        {
            castle.auxiliary_slots = auxiliary_slots;
            castle.auxiliary_count = auxiliary_count;
            castle.auxiliary_cooldown = cooldown;
            castle.auxiliary_positions = auxiliary_positions;
            castle.auxiliary_yaws = auxiliary_yaws;
            castle.auxiliary_rolls = auxiliary_rolls;
            castle.auxiliary_player_entity_indices = auxiliary_players;
        }
    }
}
