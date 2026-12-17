//! Castle spell launch, flight, site refusal and upgrade products.

use super::castle_terrain::CASTLE_CONSTRUCTION_INITIALIZED_BIT;
use crate::native_world::*;
use crate::spells::castle::source::{
    CASTLE_PLACEMENT_MARGIN, CASTLE_PROJECTILE_CLASS, CASTLE_PROJECTILE_LIFETIME_TICKS,
    CASTLE_PROJECTILE_MODEL, CASTLE_PROJECTILE_SPEED,
};

/// Effects of one 66B30/66D00 visit. The caller owns the caster's actual
/// holder relation and applies a requested clear in the same source visit.
pub(crate) struct CastleProjectileVisit {
    pub(crate) live: bool,
    pub(crate) clear_holder_owner: Option<u16>,
}

pub(super) fn castle_nearby_projectile(
    castle: CastleState,
    position: Position,
) -> bool {
    let dx = i32::from(
        i16::from_ne_bytes(castle.position.x.wrapping_sub(position.x).to_ne_bytes()).unsigned_abs(),
    );
    let dy = i32::from(
        i16::from_ne_bytes(castle.position.y.wrapping_sub(position.y).to_ne_bytes()).unsigned_abs(),
    );
    dx <= i32::from(castle.shift_pitch).saturating_add(CASTLE_PLACEMENT_MARGIN)
        && dy <= i32::from(castle.shift_roll).saturating_add(CASTLE_PLACEMENT_MARGIN)
}

pub(super) fn entity_nearby_projectile(entity: &EntitySnapshot, position: Position) -> bool {
    let dx = i32::from(
        i16::from_ne_bytes(entity.position.x.wrapping_sub(position.x).to_ne_bytes()).unsigned_abs(),
    );
    let dy = i32::from(
        i16::from_ne_bytes(entity.position.y.wrapping_sub(position.y).to_ne_bytes()).unsigned_abs(),
    );
    dx <= i32::from(entity.array_pitch()) + CASTLE_PLACEMENT_MARGIN && dy <= i32::from(entity.array_roll()) + CASTLE_PLACEMENT_MARGIN
}

/// Current records reached from the two frozen source heads at a flyer visit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CastleSiteRow {
    pub model: u8,
    pub position: Position,
    pub pitch: i16,
    pub roll: i16,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct CastleSiteRows {
    pub class3: Vec<CastleSiteRow>,
    pub model45: Vec<CastleSiteRow>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CastleUpgradeVisit {
    pub live: bool,
    pub hit_owner: Option<u16>,
    pub clear_holder_owner: Option<u16>,
}

pub(super) fn castle_site_row_nearby(row: &CastleSiteRow, position: Position) -> bool {
    let dx = i32::from(
        row.position
            .x
            .wrapping_sub(position.x)
            .cast_signed()
            .unsigned_abs(),
    );
    let dy = i32::from(
        row.position
            .y
            .wrapping_sub(position.y)
            .cast_signed()
            .unsigned_abs(),
    );
    dx <= i32::from(row.pitch) + CASTLE_PLACEMENT_MARGIN && dy <= i32::from(row.roll) + CASTLE_PLACEMENT_MARGIN
}

/// The source-shaped payload handed to `sub_69AB0`'s post-allocation
/// `sub_68E50(parent, flyer, holder)` carrier. The parent/player route
/// computes the hand displacement, terrain rollback, FOV Z offset, and
/// wrapping pitch before calling the economy allocator; keeping those values
/// together prevents the allocator from silently falling back to the raw
/// player position and zero pitch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CastleProjectileLaunchPayload {
    pub position: Position,
    pub axis_position: Position,
    pub yaw: i16,
    pub pitch: i16,
    pub source_id_entity_index: u16,
    pub source_subspell_index: u16,
    pub source_mana: i32,
    pub source_a4_byte_154: u8,
}

impl WorldObjectState {
    /// Start the ordinary human `sub_69AB0` Castle projectile path with the
    /// source-derived launch payload. The class-9/model-10 flyer is a
    /// distinct source row; collision allocates the later class-3/model-2
    /// Castle seed and leaves the player relation untouched until that
    /// seed's construction child succeeds.
    pub fn spawn_castle_projectile_with_payload(
        &mut self,
        payload: CastleProjectileLaunchPayload,
        holder_entity_index: u16,
        player_actual_speed: i16,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        let footprint = self.castle_stage_footprints.get(&1)?.clone();
        let target_castle_slot = self
            .castle_for_owner(payload.source_id_entity_index)
            .map_or(0, |castle| castle.source_entity_index);
        let axis_position = if target_castle_slot == 0 {
            payload.axis_position
        } else {
            self.castle_at(target_castle_slot)
                .map_or(payload.position, |castle| castle.position)
        };
        let (target_position, target_anchor) =
            castle_root_positions(terrain, &footprint, axis_position);
        let initial_yaw = payload.yaw;
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let projectile = CastleProjectile {
            source_entity_index,
            entity_rng,
            // `owner_entity_index` is the existing hashed carrier slot for
            // the source `id_0x1A` relation. The dedicated subspell/mana/A4
            // fields are carried by the payload so the owning world module
            // can add their lossless carrier projection without a parallel
            // side table.
            owner_entity_index: payload.source_id_entity_index,
            holder_entity_index,
            position: payload.position,
            axis_position,
            target_position,
            target_anchor,
            source_class: CASTLE_PROJECTILE_CLASS,
            source_model: CASTLE_PROJECTILE_MODEL,
            source_byte_43: if target_castle_slot == 0 { 3 } else { 10 },
            source_byte_44: if target_castle_slot == 0 { 2 } else { 43 },
            source_word_96: target_castle_slot,
            source_subspell_index: payload.source_subspell_index,
            source_mana: payload.source_mana,
            source_a4_byte_154: payload.source_a4_byte_154,
            target_castle_slot,
            yaw: initial_yaw,
            pitch: payload.pitch,
            source_roll: 0,
            source_fov: 0,
            // The production holder adapter binds particle 18 immediately
            // after allocation, before the new flyer can be scheduled.
            collision_shape: crate::combat::area::Shape {
                half_width: 0,
                half_depth: 0,
                vertical_offset: 0,
                half_height: 0,
            },
            actual_speed: CASTLE_PROJECTILE_SPEED.wrapping_add(player_actual_speed),
            minimum_speed: CASTLE_PROJECTILE_SPEED,
            life: i32::from(CASTLE_PROJECTILE_LIFETIME_TICKS),
            max_life: i32::from(CASTLE_PROJECTILE_LIFETIME_TICKS),
            control_flags: 0,
            site_rejected: false,
            active: true,
            drawing_disabled: false,
        };
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: payload.position.x,
                y: payload.position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.castle_projectiles.push(projectile);
        self.source_phase_sidecars
            .insert(source_entity_index, source_entity_index as u8);
        self.source_owner
            .insert(source_entity_index, payload.source_id_entity_index);
        Some(source_entity_index)
    }

    pub(crate) fn set_castle_projectile_shape(
        &mut self,
        slot: u16,
        shape: crate::combat::area::Shape,
    ) -> bool {
        let Some(projectile) = self
            .castle_projectiles
            .iter_mut()
            .find(|row| row.active && row.source_entity_index == slot)
        else {
            return false;
        };
        projectile.collision_shape = shape;
        true
    }

    /// Compatibility wrapper for direct economy tests and the pre-payload
    /// caller. Production code should pass the source-shaped payload above;
    /// this wrapper deliberately supplies only the old raw-position/zero-
    /// pitch defaults.
    pub fn spawn_castle_projectile(
        &mut self,
        projectile_position: Position,
        owner_entity_index: u16,
        holder_entity_index: u16,
        player_yaw: i16,
        player_next_entity: i16,
        player_actual_speed: i16,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        self.spawn_castle_projectile_with_payload(
            CastleProjectileLaunchPayload {
                position: projectile_position,
                axis_position: {
                    let mut target = projectile_position;
                    crate::move_entity(
                        &mut target,
                        player_next_entity.wrapping_add(player_yaw),
                        0,
                        4_096,
                    );
                    target.z = terrain.ground_height(target);
                    target
                },
                yaw: player_next_entity.wrapping_add(player_yaw),
                pitch: 0,
                source_id_entity_index: owner_entity_index,
                source_subspell_index: 0,
                source_mana: 0,
                source_a4_byte_154: 0,
            },
            holder_entity_index,
            player_actual_speed,
            terrain,
        )
    }

    /// Advance one class-9/model-10 Castle flyer. A new-Castle flyer starts
    /// with the source gate-only sub_66D00 visit; an occupied flyer enters
    /// CastCastleProjectile_66B30 immediately. Later callbacks use the
    /// source-shaped transport and land only on the source collision/terrain/
    /// life predicates. Allocation failure leaves the flyer live so the
    /// source collision callback can retry.
    pub fn step_castle_projectile_slot(
        &mut self,
        source_slot: u16,
        entities: &[EntitySnapshot],
        terrain: &SessionTerrain,
    ) -> bool {
        let target = self
            .castle_projectiles
            .iter()
            .find(|row| row.active && row.source_entity_index == source_slot)
            .and_then(|row| {
                if row.source_word_96 == 0 {
                    return None;
                }
                self.castle_entry(row.source_word_96)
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
                    })
                    .or_else(|| {
                        entities.get(usize::from(row.source_word_96)).map(|raw| {
                            (
                                raw.position,
                                crate::combat::area::Shape {
                                    vertical_offset: raw.array_yaw(),
                                    half_width: raw.array_pitch(),
                                    half_depth: raw.array_roll(),
                                    half_height: raw.array_fov(),
                                },
                            )
                        })
                    })
            });
        self.step_castle_projectile_slot_with_target(source_slot, entities, terrain, target)
            .live
    }

    /// `target` is the current source record at word96, resolved by the
    /// arena owner before this visit. Nonzero fixed addresses remain valid
    /// even when their record is freed or occupied by a different entity.
    pub(crate) fn step_castle_projectile_slot_with_target(
        &mut self,
        source_slot: u16,
        entities: &[EntitySnapshot],
        terrain: &SessionTerrain,
        target: Option<(Position, crate::combat::area::Shape)>,
    ) -> CastleProjectileVisit {
        self.step_castle_projectile_slot_with_target_and_site_rows(
            source_slot,
            entities,
            terrain,
            target,
            None,
        )
    }

    pub(crate) fn step_castle_projectile_slot_with_target_and_site_rows(
        &mut self,
        source_slot: u16,
        entities: &[EntitySnapshot],
        terrain: &SessionTerrain,
        target: Option<(Position, crate::combat::area::Shape)>,
        site_rows: Option<&CastleSiteRows>,
    ) -> CastleProjectileVisit {
        let Some(projectile) = self
            .castle_projectiles
            .iter()
            .find(|projectile| projectile.active && projectile.source_entity_index == source_slot)
            .copied()
        else {
            return CastleProjectileVisit {
                live: false,
                clear_holder_owner: None,
            };
        };
        if projectile.source_word_96 == 0
            && projectile.control_flags & CASTLE_CONSTRUCTION_INITIALIZED_BIT == 0
        {
            if let Some(projectile) = self.castle_projectiles.iter_mut().find(|projectile| {
                projectile.active && projectile.source_entity_index == source_slot
            }) {
                projectile.control_flags |= CASTLE_CONSTRUCTION_INITIALIZED_BIT;
            }
            if self.castle_projectile_site_blocked_with_rows(
                projectile.position,
                entities,
                terrain,
                site_rows,
            ) {
                self.disable_castle_projectile(source_slot, true);
                return CastleProjectileVisit {
                    live: false,
                    clear_holder_owner: Some(projectile.owner_entity_index),
                };
            }
            return CastleProjectileVisit {
                live: true,
                clear_holder_owner: None,
            };
        }
        let target_position = target.map_or(projectile.axis_position, |target| target.0);
        let (landed, _gate_blocked, landing_position) = {
            let mut moved = projectile;
            let mut flight = crate::spells::castle::CastleFlight {
                position: moved.position,
                yaw: moved.yaw,
                pitch: moved.pitch,
                speed: moved.actual_speed,
                minimum_speed: moved.minimum_speed,
            };
            (moved.source_roll, moved.source_fov) = flight.advance(target_position);
            moved.position = flight.position;
            moved.yaw = flight.yaw;
            moved.pitch = flight.pitch;
            moved.actual_speed = flight.speed;
            let castle_hit = target.filter(|(position, shape)| {
                projectile.source_word_96 != 0
                    && model76_sub106c0_matches(
                        moved.position,
                        moved.collision_shape.vertical_offset,
                        moved.collision_shape.half_width,
                        moved.collision_shape.half_depth,
                        moved.collision_shape.half_height,
                        *position,
                        shape.vertical_offset,
                        shape.half_width,
                        shape.half_depth,
                        shape.half_height,
                    )
            });
            if let Some((position, _)) = castle_hit {
                moved.position = position;
            }
            let mut terrain_hit = false;
            if castle_hit.is_none() {
                let ground = terrain.ground_height(moved.position);
                let ceiling = (terrain.map_type == MapType::Cave)
                    .then(|| terrain.ceiling_height(moved.position))
                    .flatten();
                if let Some(height) = crate::spells::castle::terrain_contact(
                    moved.position,
                    ground,
                    ceiling,
                    moved.collision_shape,
                ) {
                    moved.position.z = height;
                    terrain_hit = true;
                }
            }
            let hit = castle_hit.is_some() || terrain_hit;
            if !hit {
                moved.life = moved.life.wrapping_sub(1);
            }
            let collision_landed = hit || moved.life < 0;
            // `sub_66D00` re-runs `sub_11CB0` after movement.  A failed
            // later gate is reached only after the castle-hit, terrain, and
            // life branches have all failed.  It is then itself the source
            // landing predicate: rotate yaw by 0x400 and perform one
            // same-speed bounce before allocation.
            let gate_blocked = !collision_landed
                && projectile.source_word_96 == 0
                && self.castle_projectile_site_blocked_with_rows(
                    moved.position,
                    entities,
                    terrain,
                    site_rows,
                );
            let landed = collision_landed || gate_blocked;
            if gate_blocked {
                let reverse_yaw = (moved.yaw.wrapping_add(0x400)) & 0x07ff;
                crate::move_entity(
                    &mut moved.position,
                    reverse_yaw,
                    moved.pitch,
                    moved.actual_speed,
                );
            }
            if let Some(live) = self
                .castle_projectiles
                .iter_mut()
                .find(|live| live.active && live.source_entity_index == source_slot)
            {
                *live = moved;
                let _ = self.map_chains.sync_entity(RenderableMapSeed {
                    entity_index: source_slot,
                    active: true,
                    x: moved.position.x,
                    y: moved.position.y,
                });
            }
            (landed, gate_blocked, moved.position)
        };
        if !landed {
            return CastleProjectileVisit {
                live: true,
                clear_holder_owner: None,
            };
        }
        if projectile.source_byte_43 == 3 && projectile.source_byte_44 == 2 {
            if projectile.source_word_96 != 0
                && self
                    .castle_for_owner(projectile.owner_entity_index)
                    .is_some()
            {
                self.disable_castle_projectile(source_slot, false);
                return CastleProjectileVisit {
                    live: false,
                    clear_holder_owner: None,
                };
            }
            let footprint = self.castle_stage_footprints.get(&1).cloned();
            let Some(footprint) = footprint else {
                return CastleProjectileVisit {
                    live: true,
                    clear_holder_owner: None,
                };
            };
            let (root_position, construction_anchor) =
                castle_root_positions(terrain, &footprint, landing_position);
            if self
                .allocate_castle_root_seed(
                    root_position,
                    construction_anchor,
                    projectile.owner_entity_index,
                )
                .is_none()
            {
                return CastleProjectileVisit {
                    live: true,
                    clear_holder_owner: (projectile.source_word_96 != 0)
                        .then_some(projectile.owner_entity_index),
                };
            }
        } else if self
            .allocate_castle_upgrade_product(landing_position, projectile.owner_entity_index)
            .is_none()
        {
            return CastleProjectileVisit {
                live: true,
                clear_holder_owner: (projectile.source_word_96 != 0)
                    .then_some(projectile.owner_entity_index),
            };
        }
        self.disable_castle_projectile(source_slot, false);
        CastleProjectileVisit {
            live: false,
            clear_holder_owner: None,
        }
    }

    pub(crate) fn allocate_castle_upgrade_product(
        &mut self,
        position: Position,
        owner_entity_index: u16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let product = CastleChild {
            source_entity_index,
            entity_rng,
            id_entity_index: owner_entity_index,
            source_class: 10,
            // sub_502B0 leaves NewEvent's parent zero. 389F0 resolves the
            // owner's current Castle rather than storing a root relation.
            parent_entity_index: 0,
            owner_entity_index,
            player_entity_index: 0,
            position,
            axis_position: Position::default(),
            model: 43,
            action: 45,
            mana: 0,
            max_mana: 0,
            life: 8,
            max_life: 8,
            speed: 0,
            target_sphere_slot: 0,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            damage_attacker_entity_index: 0,
            killer_entity_index: 0,
            source_byte_3e: 0,
            source_byte_39: 0,
            source_byte_3b: 0,
            cave_collision_cooldown: 0,
            source_dword_10: 0,
            source_word_2e: 0,
            construction_target_height: 0,
            source_subspell_index: 64_000,
            yaw: 512,
            roll: 512,
            visual_index: 0,
            control_flags: 1,
            chain_previous_slot: 0,
            chain_next_slot: 0,
            source_byte_43: 0,
            source_word_4a: 0,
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
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.castle_children.push(product);
        Some(source_entity_index)
    }

    /// Complete sub_502B0's particle-41 binding before the product's source
    /// visit. SetEntityShiftRot replaces its three horizontal/FOV extents but
    /// leaves the particle's vertical offset intact.
    pub(crate) fn bind_castle_upgrade_particle(
        &mut self,
        slot: u16,
        particle: &ParticleParameter,
    ) -> bool {
        let Some(product) = self.castle_children.iter_mut().find(|child| {
            child.active
                && child.source_entity_index == slot
                && child.model == 43
                && child.action == 45
        }) else {
            return false;
        };
        product.visual_index = 41;
        product.yaw = particle.rotation_speed / 2;
        true
    }

    /// Source `sub_11CB0`/`sub_11C80`'s first flyer-tick placement gate for
    /// the non-cave Day route. Production callers supply the current rows
    /// reached through the frozen source heads. BUILD payloads are not
    /// placement validity.
    pub(crate) fn castle_projectile_site_blocked(
        &self,
        position: Position,
        entities: &[EntitySnapshot],
        terrain: &SessionTerrain,
    ) -> bool {
        self.castle_projectile_site_blocked_with_rows(position, entities, terrain, None)
    }

    pub(crate) fn castle_projectile_site_blocked_with_rows(
        &self,
        position: Position,
        entities: &[EntitySnapshot],
        terrain: &SessionTerrain,
        site_rows: Option<&CastleSiteRows>,
    ) -> bool {
        let start_x = (position.x >> 8) as u8;
        let start_y = (position.y >> 8) as u8;
        let nearby = if let Some(rows) = site_rows {
            rows.class3
                .iter()
                .any(|row| row.model == 2 && castle_site_row_nearby(row, position))
                || rows
                    .model45
                    .iter()
                    .any(|row| castle_site_row_nearby(row, position))
        } else {
            let nearby_castle = self.live_castles().any(|castle| {
                castle.source_class == 3
                    && castle.source_model == 2
                    && castle_nearby_projectile(*castle, position)
            }) || entities.iter().any(|entity| {
                entity.active
                    && entity.life >= 0
                    && entity.class == 3
                    && entity.model == 2
                    && entity_nearby_projectile(entity, position)
            });
            let nearby_model45 = entities.iter().any(|entity| {
                entity.active
                    && entity.class == 10
                    && entity.model == 45
                    && entity_nearby_projectile(entity, position)
            });
            nearby_castle || nearby_model45
        };
        if nearby {
            return true;
        }
        for row in 0..8_u8 {
            for column in 0..8_u8 {
                let flags = terrain.angle_flags(crate::Tile {
                    x: start_x.wrapping_sub(8).wrapping_add(column),
                    y: start_y.wrapping_sub(8).wrapping_add(row),
                });
                if flags.cast_signed() < 0 || (terrain.map_type == MapType::Cave && flags & 8 != 0)
                {
                    return true;
                }
            }
        }
        false
    }

    pub(crate) fn disable_castle_projectile(&mut self, source_slot: u16, site_rejected: bool) {
        let Some(projectile) = self
            .castle_projectiles
            .iter_mut()
            .find(|projectile| projectile.active && projectile.source_entity_index == source_slot)
        else {
            return;
        };
        // DisableEntityDrawing hides the source row but does not call
        // SetMapEntity. The row remains map/arena-reserved until the next
        // UpdateEntities hidden-row prepass reclaims it.
        projectile.active = false;
        projectile.drawing_disabled = true;
        projectile.site_rejected = site_rejected;
    }

    #[must_use]
    pub fn rejected_castle_projectile_holder(&self, source_slot: u16) -> Option<u16> {
        self.castle_projectiles
            .iter()
            .find(|projectile| {
                projectile.source_entity_index == source_slot
                    && projectile.site_rejected
                    && !projectile.active
            })
            .map(|projectile| projectile.holder_entity_index)
    }

    pub(crate) fn castle_holder_source_visit(&self, slot: u16) -> Option<(u16, bool)> {
        let castle = self.castle_at(slot)?;
        let busy = match (castle.action, castle.build_state) {
            (5, 2) => false,
            (5, 3 | 5) => true,
            (4, _) if castle.timer > 1 => true,
            _ => return None,
        };
        Some((castle.source_id_entity_index, busy))
    }

    /// `sub_6D880(root)` in state 2 clears root word2c after the caller
    /// has resolved its actual Castle holder. At that source point word2e
    /// is still 2, so `SetSpell` only requeues word2c before clearing it.
    pub(crate) fn clear_castle_release_cooldown(&mut self, slot: u16) -> bool {
        let Some(castle) = self
            .castle_at_mut(slot)
            .filter(|castle| castle.action == 5 && castle.build_state == 2)
        else {
            return false;
        };
        castle.auxiliary_cooldown = 0;
        true
    }

    pub(crate) fn take_castle_upgrade_holder_clear_owners(&mut self) -> Vec<u16> {
        let pending = self
            .live_castles()
            .filter(|castle| castle.upgrade_holder_clear_pending)
            .map(|castle| (castle.source_entity_index, castle.source_id_entity_index))
            .collect::<Vec<_>>();
        let mut owners = Vec::with_capacity(pending.len());
        for (slot, owner) in pending {
            if let Some(castle) = self.castle_at_mut(slot) {
                castle.upgrade_holder_clear_pending = false;
                owners.push(owner);
            }
        }
        owners
    }
}
