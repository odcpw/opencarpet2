//! Mana sphere creation, movement, ownership, merge and resource projection.

#[cfg(test)]
use super::test_support::{CLAIMED_SPHERE_LIFT_TRACE, ClaimedSphereLiftReceipt};
use crate::native_world::*;

impl WorldObjectState {
    /// Source `TransformEntityToManaSphere_36BA0` with `use_mana_fraction`
    /// false. Allocation failure occurs after the dying source RNG write and
    /// does not consume a free slot or create a partial sphere.
    pub fn spawn_mana_sphere_from_death(
        &mut self,
        source_entity_index: u16,
        position: Position,
        source_yaw: i16,
        source_rng_after_death: u16,
        mana: i32,
        owner_entity_index: u16,
        terrain: &SessionTerrain,
    ) -> Option<u32> {
        self.spawn_mana_spheres_from_death(
            source_entity_index,
            position,
            source_yaw,
            source_rng_after_death,
            mana,
            owner_entity_index,
            false,
            terrain,
        )
        .into_iter()
        .next()
    }

    /// Source `TransformEntityToManaSphere_36BA0`. With `use_mana_fraction`
    /// enabled, the pinned C++ shadows its outer `manaFraction`: the loop still
    /// creates one sphere containing the full remainder. Preserve that behavior,
    /// including the dying RNG/owner writes when allocation is exhausted.
    pub fn spawn_mana_spheres_from_death(
        &mut self,
        source_entity_index: u16,
        position: Position,
        source_yaw: i16,
        source_rng_after_death: u16,
        mana: i32,
        owner_entity_index: u16,
        use_mana_fraction: bool,
        terrain: &SessionTerrain,
    ) -> Vec<u32> {
        if mana <= 0 {
            return Vec::new();
        }
        self.source_rng
            .insert(source_entity_index, source_rng_after_death);
        // TransformEntityToManaSphere_36BA0 clears the dying source's owner
        // relation after the sphere loop, even when the arena is exhausted.
        self.source_owner.insert(source_entity_index, 0);
        let fraction = crate::combat::actors::death_mana_sphere_count(mana, use_mana_fraction);
        let mut sphere_ids = Vec::with_capacity(fraction);
        for _ in 0..fraction {
            let Some(sphere_slot) = self.allocate_slot() else {
                break;
            };
            sphere_ids.push(self.initialize_death_mana_sphere_at_slot(
                sphere_slot,
                source_entity_index,
                position,
                source_yaw,
                mana,
                owner_entity_index,
                terrain,
            ));
        }
        sphere_ids
    }

    /// Initialize the model-39 death packet in a slot already allocated by the
    /// canonical source arena. Allocation and parent alias resolution belong
    /// to the caller; this constructor consumes only the child's RNG stream.
    pub(crate) fn initialize_death_mana_sphere_at_slot(
        &mut self,
        sphere_slot: u16,
        source_entity_index: u16,
        position: Position,
        source_yaw: i16,
        mana: i32,
        owner_entity_index: u16,
        terrain: &SessionTerrain,
    ) -> u32 {
        let sphere_seed = self.new_event_rng(sphere_slot);
        let sphere = crate::native_world::mana_sphere::from_death(
            sphere_slot,
            sphere_seed,
            position,
            source_yaw,
            mana,
            owner_entity_index,
            terrain,
        );
        self.spheres.push(sphere);
        self.refresh_owner_mana_rows();
        self.events.push(EconomyEvent::ManaSphereSpawned {
            sphere_id: sphere.id,
            source_entity_index,
            mana,
        });
        sphere.id
    }

    pub fn claim_mana_sphere(&mut self, sphere_slot: u16, owner_entity_index: u16) -> bool {
        let Some(sphere) = self
            .spheres
            .iter_mut()
            .find(|sphere| sphere.active && sphere.source_entity_index == sphere_slot)
        else {
            return false;
        };
        if sphere.owner_entity_index == owner_entity_index
            && sphere.player_entity_index == owner_entity_index
        {
            return false;
        }
        sphere.owner_entity_index = owner_entity_index;
        // The staged claim represents the result of the source possession
        // mailbox: Castle and balloon consumers read playerEntityIndex, not
        // the economy's owner projection. An ownership change also cancels
        // the previous defender's attraction, as TransformArcherToMana does.
        if sphere.player_entity_index != owner_entity_index {
            sphere.player_entity_index = owner_entity_index;
            sphere.control_flags &= !0x40;
        }
        self.events.push(EconomyEvent::ManaSphereClaimed {
            sphere_id: sphere.id,
            owner_entity_index,
        });
        self.refresh_owner_mana_rows();
        true
    }

    pub(crate) fn step_mana_sphere_slot_with_owner_resources(
        &mut self,
        sphere_slot: u16,
        terrain: &SessionTerrain,
        entities: &mut [EntitySnapshot],
        color_base_for_owner: impl Fn(u16) -> u16,
        owner_resources: impl Fn(&WorldObjectState, &[EntitySnapshot], u16) -> (u8, i32),
        attraction_target: Option<Position>,
    ) -> bool {
        let Some(sphere_index) = self
            .spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == sphere_slot)
        else {
            return false;
        };
        // Source byte1 bit8 skips this entire callback body once, including
        // the color update; the common phase epilogue still runs.
        if self.spheres[sphere_index].control_flags & 0x800 != 0 {
            let sphere = &mut self.spheres[sphere_index];
            sphere.control_flags &= !0x800;
            sphere.phase = sphere.phase.wrapping_add(1);
            return true;
        }
        let owner_changed = self.spheres[sphere_index].incoming_owner_entity_index != 0
            && self.spheres[sphere_index].incoming_owner_entity_index
                != self.spheres[sphere_index].player_entity_index;
        // `TransformArcherToMana_35940` consumes the model-12 mailbox before
        // movement. A tier-0 pulse transfers only when the raw protected bit
        // is clear. The accepted source branch writes `word_0x68` into
        // `playerEntityIndex_0x94`; keep the semantic owner projection on the
        // same side so Castle defenders consume the authoritative relation.
        let claimed_owner = {
            let sphere = &mut self.spheres[sphere_index];
            let pending_owner = sphere.incoming_owner_entity_index;
            if pending_owner == 0 {
                None
            } else {
                let payload = sphere.incoming_possession_payload;
                sphere.incoming_owner_entity_index = 0;
                sphere.incoming_possession_payload = 0;
                let protected = sphere.control_flags & 0x0020_0000 != 0;
                // sub_35940 compares word68 with the source word94 relation,
                // which Nyphur can provisionally change before its pulse lands.
                if sphere.player_entity_index != pending_owner && (payload != 0 || !protected) {
                    sphere.owner_entity_index = pending_owner;
                    sphere.player_entity_index = pending_owner;
                    sphere.control_flags &= !0x40;
                    if payload != 0 {
                        sphere.control_flags |= 0x0020_0000;
                    }
                    Some((sphere.id, pending_owner))
                } else {
                    None
                }
            }
        };
        if let Some((sphere_id, owner_entity_index)) = claimed_owner {
            self.events.push(EconomyEvent::ManaSphereClaimed {
                sphere_id,
                owner_entity_index,
            });
        }
        // `TransformArcherToMana_35940` consumes the source-linked attraction
        // mailbox into its XY velocity before the ordinary sphere physics.
        // The nonzero mailbox also suppresses Cave recovery for this visit.
        let attraction = {
            let sphere = self.spheres[sphere_index];
            (
                sphere.attraction_source_entity_index,
                sphere.attraction_step,
            )
        };
        if attraction.0 != 0 {
            if let Some(target_position) = attraction_target {
                let heading = i16::try_from(heading_for_positions(
                    self.spheres[sphere_index].position,
                    target_position,
                ))
                .expect("Level 2 attraction heading fits i16");
                let mut displacement = Position::default();
                crate::move_entity(
                    &mut displacement,
                    heading,
                    0,
                    i16::try_from(attraction.1).expect("Level 2 attraction step fits i16"),
                );
                let sphere = &mut self.spheres[sphere_index];
                sphere.velocity_x = displacement.x.cast_signed();
                sphere.velocity_y = displacement.y.cast_signed();
                sphere.yaw = heading;
            }
            let sphere = &mut self.spheres[sphere_index];
            sphere.attraction_source_entity_index = 0;
            sphere.attraction_step = 0;
            sphere.attraction_distance_high = 0;
        }

        // `TransformArcherToMana_35940` also consumes the class-3/model-3
        // carrier relation written by `AddBallon_60AB0`. While linked, the
        // sphere skips ordinary rolling physics, moves 16 source units toward
        // the exact carrier inside the 1,024-unit attraction radius, then
        // converges vertically in 32-unit steps once X/Y coincide. Without
        // this callback the carrier can schedule a valid target forever but
        // can never satisfy its strict 3D collection AABB at ground clearance.
        let assigned_carrier_slot = self.spheres[sphere_index].assigned_carrier_id;
        if assigned_carrier_slot != 0 {
            let carrier = u16::try_from(assigned_carrier_slot).ok().and_then(|slot| {
                self.carriers
                    .iter()
                    .find(|carrier| carrier.active && carrier.source_entity_index == slot)
                    .copied()
            });
            if let Some(carrier) = carrier {
                let sphere = &mut self.spheres[sphere_index];
                sphere.vertical_velocity = 128;
                sphere.yaw =
                    i16::try_from(heading_for_positions(sphere.position, carrier.position))
                        .expect("carrier-attracted mana-sphere heading fits");
                let distance = wrapping_target_distance(sphere.position, carrier.position);
                if distance <= MANA_CARRIER_ATTRACTION_RADIUS {
                    if distance >= 16 {
                        crate::move_entity(
                            &mut sphere.position,
                            sphere.yaw,
                            0,
                            MANA_CARRIER_ATTRACTION_SPEED,
                        );
                    } else {
                        sphere.position.x = carrier.position.x;
                        sphere.position.y = carrier.position.y;
                        if sphere.position.z >= carrier.position.z {
                            if i32::from(sphere.position.z) > i32::from(carrier.position.z) + 512 {
                                sphere.position.z = sphere
                                    .position
                                    .z
                                    .wrapping_sub(MANA_CARRIER_ATTRACTION_VERTICAL_STEP);
                            }
                        } else {
                            sphere.position.z = sphere
                                .position
                                .z
                                .wrapping_add(MANA_CARRIER_ATTRACTION_VERTICAL_STEP);
                        }
                    }
                    let ground = terrain.ground_height(sphere.position);
                    if sphere.position.z < ground {
                        sphere.position.z = ground;
                    }
                } else {
                    sphere.assigned_carrier_id = 0;
                }
            } else {
                self.spheres[sphere_index].assigned_carrier_id = 0;
            }
            self.spheres[sphere_index].phase = self.spheres[sphere_index].phase.wrapping_add(1);
            let sphere = self.spheres[sphere_index];
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: sphere_slot,
                    active: true,
                    x: sphere.position.x,
                    y: sphere.position.y,
                })
                .expect("carrier-attracted mana-sphere source slot fits the map chain");
            self.refresh_owner_mana_rows();
            return true;
        }

        // TransformArcherToMana35940 reads the current occupant at word96. Castle3/3
        // collectors own a typed arena row with an inactive raw shadow;
        // creature5/23 instead owns its raw word2c lift step. Never let an
        // old sidecar or raw shadow override a different current occupant.
        let defender_attracted = self.spheres[sphere_index].control_flags & 0x40 != 0;
        if defender_attracted {
            let defender_slot = self.spheres[sphere_index].assigned_defender_slot;
            let current = self.live_arena_cursor_row(defender_slot);
            let holder = if defender_slot == 0 {
                None
            } else if current.is_some_and(|row| row.kind == ArenaObjectKind::CastleDefender)
            {
                self.castle_children
                    .iter()
                    .find(|child| {
                        child.active
                            && child.source_entity_index == defender_slot
                            && child.source_class == 3
                            && child.model == 3
                    })
                    .map(|child| (child.position, 32_i16))
            } else if current.is_none() {
                entities
                    .get(usize::from(defender_slot))
                    .filter(|entity| entity.index == defender_slot)
                    .and_then(|entity| match (entity.class, entity.model) {
                        (3, 3) => Some((entity.position, 32_i16)),
                        (5, 23) => Some((
                            entity.position,
                            i16::from_le_bytes([entity.record[48], entity.record[49]]),
                        )),
                        _ => None,
                    })
            } else {
                None
            };
            let mut position_changed = false;
            if let Some((holder_position, lift_step)) = holder {
                #[cfg(test)]
                let handles = (
                    crate::campaign::source_arena::SourceEntityHandle {
                        source_slot: sphere_slot,
                        generation: self.slot_generation(sphere_slot),
                    },
                    crate::campaign::source_arena::SourceEntityHandle {
                        source_slot: defender_slot,
                        generation: self.slot_generation(defender_slot),
                    },
                );
                let sphere = &mut self.spheres[sphere_index];
                sphere.vertical_velocity = 128;
                sphere.yaw = i16::try_from(heading_for_positions(sphere.position, holder_position))
                    .expect("holder-attracted mana-sphere heading fits");
                let distance = wrapping_target_distance(sphere.position, holder_position);
                if distance <= 1_024 {
                    let mut predicted = sphere.position;
                    if distance >= 16 {
                        crate::move_entity(&mut predicted, sphere.yaw, 0, 16);
                    } else {
                        predicted.x = holder_position.x;
                        predicted.y = holder_position.y;
                        if predicted.z >= holder_position.z {
                            if i32::from(predicted.z) > i32::from(holder_position.z) + 512 {
                                predicted.z = predicted.z.wrapping_sub(lift_step);
                            }
                        } else {
                            predicted.z = predicted.z.wrapping_add(lift_step);
                        }
                    }
                    let ground = terrain.ground_height(predicted);
                    if ground > predicted.z {
                        predicted.z = ground;
                    }
                    #[cfg(test)]
                    let before = sphere.position;
                    terrain.set_source_predicted_position(predicted);
                    sphere.position = predicted;
                    #[cfg(test)]
                    CLAIMED_SPHERE_LIFT_TRACE.with(|trace| {
                        if let Some(receipts) = trace.borrow_mut().as_mut() {
                            receipts.push(ClaimedSphereLiftReceipt {
                                sphere: handles.0,
                                holder: handles.1,
                                before,
                                holder_position,
                                lift_step,
                                proposal: terrain.source_predicted_position(),
                                after: sphere.position,
                            });
                        }
                    });
                    position_changed = true;
                } else {
                    sphere.control_flags &= !0x40;
                }
            } else {
                self.spheres[sphere_index].control_flags &= !0x40;
            }

            if position_changed {
                let position = self.spheres[sphere_index].position;
                self.map_chains
                    .sync_entity(RenderableMapSeed {
                        entity_index: sphere_slot,
                        active: true,
                        x: position.x,
                        y: position.y,
                    })
                    .expect("holder-attracted sphere source slot fits the map chain");
            }
            let sphere = &mut self.spheres[sphere_index];
            sphere.advance_temporary_lifetime();
            sphere.phase = sphere.phase.wrapping_add(1);
            self.refresh_owner_mana_rows();
            return true;
        }
        let grounded;
        {
            let sphere = &mut self.spheres[sphere_index];
            let previous = sphere.position;
            sphere.velocity_x = sphere
                .velocity_x
                .clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY);
            sphere.velocity_y = sphere
                .velocity_y
                .clamp(-MANA_SPHERE_MAX_XY_VELOCITY, MANA_SPHERE_MAX_XY_VELOCITY);
            let mut predicted = Position {
                x: previous.x.wrapping_add_signed(sphere.velocity_x),
                y: previous.y.wrapping_add_signed(sphere.velocity_y),
                z: previous.z.wrapping_add(sphere.vertical_velocity),
            };
            sphere.vertical_velocity = sphere.vertical_velocity.wrapping_sub(MANA_SPHERE_GRAVITY);
            if sphere.vertical_velocity < MANA_SPHERE_TERMINAL_VELOCITY {
                sphere.vertical_velocity = MANA_SPHERE_TERMINAL_VELOCITY;
            }
            let fov = sphere.collision_fov;
            // sub_11E70 ignores predicted Z and compares promoted source
            // words strictly. Model39 retains NewEvent descriptor59, whose
            // word_c is zero. This handler does not test the map angle bit.
            let cave_blocked = |position| {
                terrain.ceiling_height(position).is_some_and(|ceiling| {
                    i32::from(fov) + i32::from(terrain.ground_height(position)) > i32::from(ceiling)
                })
            };
            if terrain.map_type == MapType::Cave && cave_blocked(predicted) {
                if attraction.0 != 0 {
                    predicted = previous;
                } else {
                    sphere.actual_speed = 256;
                    let mut recovered = false;
                    'search: for offset in (170..=1_020).step_by(170) {
                        for signed_offset in [offset, -offset] {
                            let heading =
                                ((i32::from(sphere.yaw) + 512 + signed_offset) & 0x07ff) as i16;
                            predicted = previous;
                            crate::move_entity(&mut predicted, heading, 0, sphere.actual_speed);
                            predicted.z = terrain.ground_height(predicted);
                            if !cave_blocked(predicted) {
                                sphere.yaw = heading;
                                sphere.roll = heading;
                                recovered = true;
                                break 'search;
                            }
                        }
                    }
                    if !recovered {
                        sphere.velocity_x = 64;
                        sphere.velocity_y = 64;
                        predicted.x = previous.x.wrapping_add(64);
                        predicted.y = previous.y.wrapping_add(64);
                        // Source retains the final failed probe's ground Z.
                    }
                }
                sphere.vertical_velocity = -128;
            }
            let ground = terrain.ground_height(predicted);
            if predicted.z < ground {
                predicted.z = ground;
                sphere.vertical_velocity = -(sphere.vertical_velocity / 4);
                if sphere.vertical_velocity <= 16 {
                    sphere.vertical_velocity = 0;
                }
            }
            if let Some(ceiling) = terrain.ceiling_height(predicted) {
                let cap = ceiling.wrapping_sub(sphere.collision_fov);
                if cap < predicted.z {
                    sphere.vertical_velocity = -sphere.vertical_velocity.abs();
                    predicted.z = cap;
                }
            }
            sphere.position = predicted;
            grounded = predicted.z == ground;
            if grounded {
                let [_, tile_x] = sphere.position.x.to_le_bytes();
                let [_, tile_y] = sphere.position.y.to_le_bytes();
                let sample = |x: u8, y: u8| {
                    i32::from(terrain.ground_height(Position {
                        x: u16::from(x) << 8,
                        y: u16::from(y) << 8,
                        z: 0,
                    })) / 32
                };
                let height_00 = sample(tile_x, tile_y);
                let height_10 = sample(tile_x.wrapping_add(1), tile_y);
                let height_11 = sample(tile_x.wrapping_add(1), tile_y.wrapping_add(1));
                let height_01 = sample(tile_x, tile_y.wrapping_add(1));
                let slope_x = height_00 - height_10 - height_11 + height_01;
                let slope_y = height_00 + height_10 - height_11 - height_01;
                sphere.velocity_x = sphere
                    .velocity_x
                    .wrapping_add(i16::try_from(slope_x).expect("Level 2 slope impulse fits"));
                sphere.velocity_y = sphere
                    .velocity_y
                    .wrapping_add(i16::try_from(slope_y).expect("Level 2 slope impulse fits"));
                sphere.velocity_x = i16::try_from(i32::from(sphere.velocity_x) * 250 / 256)
                    .expect("Level 2 sphere velocity fits");
                sphere.velocity_y = i16::try_from(i32::from(sphere.velocity_y) * 250 / 256)
                    .expect("Level 2 sphere velocity fits");
            }
        }
        let position = self.spheres[sphere_index].position;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: sphere_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("Level 2 sphere source slot fits the map chain");

        let merge_suppressed = self.spheres[sphere_index].control_flags
            & MANA_SPHERE_TARGET_SUPPRESSION_BIT
            != 0;
        if grounded && !merge_suppressed {
            let sphere = self.spheres[sphere_index];
            let absorbed_slot = first_colliding_mana_sphere_slot(
                &self.map_chains,
                &self.spheres,
                sphere_slot,
                sphere,
            );
            if let Some(absorbed_slot) = absorbed_slot {
                self.merge_mana_spheres_with_owner_resources(
                    sphere_slot,
                    absorbed_slot,
                    Some(entities),
                    &owner_resources,
                );
            }
        }
        let sphere = self
            .spheres
            .iter_mut()
            .find(|sphere| sphere.active && sphere.source_entity_index == sphere_slot)
            .expect("the source sphere remains after absorbing a collision peer");
        // Source36920 follows collision/merge in the ordinary movement
        // branch, and is skipped while fading unless a new owner was offered.
        if !merge_suppressed || owner_changed {
            sphere.apply_particle_color(color_base_for_owner(sphere.player_entity_index));
        }
        sphere.advance_temporary_lifetime();
        sphere.phase = sphere.phase.wrapping_add(1);
        self.refresh_owner_mana_rows();
        true
    }

    /// Source `sub_36D50`: merge one active mana sphere into another and
    /// preserve owner arbitration. Neutral ownership adopts the other owner;
    /// class-10 owners yield to a non-class-10 owner; otherwise the source
    /// compares imported owner max-mana values (ties select the source side).
    pub fn merge_mana_spheres(&mut self, target_slot: u16, source_slot: u16) -> bool {
        self.merge_mana_spheres_with_entities(target_slot, source_slot, None)
    }

    pub(crate) fn merge_mana_spheres_with_entities(
        &mut self,
        target_slot: u16,
        source_slot: u16,
        entities: Option<&mut [EntitySnapshot]>,
    ) -> bool {
        self.merge_mana_spheres_with_owner_resources(
            target_slot,
            source_slot,
            entities,
            &|economy, rows, slot| economy.current_owner_resources(rows, slot),
        )
    }

    pub(crate) fn current_owner_resources(
        &self,
        entities: &[EntitySnapshot],
        slot: u16,
    ) -> (u8, i32) {
        let raw = entities.get(usize::from(slot));
        let Some(current) = self.live_arena_cursor_row(slot) else {
            return raw.map_or_else(
                || {
                    (
                        self.owner_class.get(&slot).copied().unwrap_or_default(),
                        self.owner_max_mana.get(&slot).copied().unwrap_or_default(),
                    )
                },
                |row| (row.class, row.max_mana),
            );
        };
        let class = self
            .live_arena_class_action(slot, current.kind)
            .map(|(class, _)| class)
            .or_else(|| raw.map(|row| row.class))
            .unwrap_or_default();
        let max_mana = match current.kind {
            ArenaObjectKind::CastleRoot => self.castle_at(slot).map(|row| row.mana_capacity),
            ArenaObjectKind::CastleDefender => self
                .castle_children
                .iter()
                .find(|row| row.active && row.source_entity_index == slot)
                .map(|row| row.max_mana),
            ArenaObjectKind::ManaCarrier => self
                .carriers
                .iter()
                .find(|row| row.active && row.source_entity_index == slot)
                .map(|row| row.max_mana),
            _ => None,
        }
        .or_else(|| raw.map(|row| row.max_mana))
        .or_else(|| self.owner_max_mana.get(&slot).copied())
        .unwrap_or_default();
        (class, max_mana)
    }

    pub(crate) fn merge_mana_spheres_with_owner_resources(
        &mut self,
        target_slot: u16,
        source_slot: u16,
        mut entities: Option<&mut [EntitySnapshot]>,
        owner_resources: &impl Fn(&WorldObjectState, &[EntitySnapshot], u16) -> (u8, i32),
    ) -> bool {
        if target_slot == source_slot {
            return false;
        }
        let Some(target_index) = self
            .spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == target_slot)
        else {
            return false;
        };
        let Some(source_index) = self
            .spheres
            .iter()
            .position(|sphere| sphere.active && sphere.source_entity_index == source_slot)
        else {
            return false;
        };
        let source = self.spheres[source_index];
        let rows = entities.as_deref().unwrap_or(&[]);
        let target_resources =
            owner_resources(self, rows, self.spheres[target_index].player_entity_index);
        let source_resources = owner_resources(self, rows, source.player_entity_index);
        let source_mana = self.spheres[source_index].mana;
        let target_id = self.spheres[target_index].id;
        let source_id = self.spheres[source_index].id;
        let source_entity_rng = self.spheres[source_index].entity_rng;
        let source_position = self.spheres[source_index].position;
        if let Some(raw) = entities
            .as_deref_mut()
            .and_then(|rows| rows.get_mut(usize::from(source_slot)))
        {
            // sub_57F20 clears the class but leaves this fixed record and its
            // next_0 readable until NewEvent overwrites the slot. A later
            // Castle scan tests model39 even when this record is class zero.
            let source = self.spheres[source_index];
            raw.retain_mana_sphere_source(&source);
        }
        crate::native_world::mana_sphere::absorb(
            &mut self.spheres[target_index],
            source,
            target_resources,
            source_resources,
        );
        let owner = self.spheres[target_index].owner_entity_index;
        self.spheres[source_index].assigned_carrier_id = 0;
        self.spheres[source_index].assigned_defender_slot = 0;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: false,
                x: source_position.x,
                y: source_position.y,
            })
            .expect("Level 2 merged sphere source slot fits the map chain");
        self.events.push(EconomyEvent::ManaSpheresMerged {
            target_sphere_id: target_id,
            source_sphere_id: source_id,
            owner_entity_index: owner,
            mana: source_mana,
        });
        self.spheres.remove(source_index);
        self.release_slot(source_slot, Some(source_entity_rng));
        self.refresh_owner_mana_rows();
        true
    }

    pub(crate) fn install_owner_mana_row(
        &mut self,
        source_entity_index: u16,
        source_class: u8,
        source_model: u8,
        player_entity_index: u16,
        mana: i32,
    ) {
        if !owner_mana_row_qualifies(source_class, source_model) {
            return;
        }
        self.owner_mana_rows.retain(|row| {
            row.source_entity_index != source_entity_index
                || !owner_mana_row_qualifies(row.source_class, row.source_model)
        });
        self.owner_mana_rows.push(OwnerManaRow {
            source_entity_index,
            source_class,
            source_model,
            player_entity_index,
            mana,
            active: true,
        });
    }
}
