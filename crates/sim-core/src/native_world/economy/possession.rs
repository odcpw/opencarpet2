//! Possession flyer, ownership pulse and mailbox lifetimes.

#[cfg(test)]
use super::test_support::{POSSESSION_TRACE, PossessionSourceReceipt};
use crate::native_world::*;

/// `sub_65580` adds the model-39 source yaw (28 in the pinned Level 2
/// package) while a Possession flyer copies its collision contact.
pub(crate) const POSSESSION_TARGET_Z_SHIFT: i16 = 28;
/// Source `sub_69640`'s tiered Possession constructor values. The direct
/// source profile supplies the physical tier; this arena helper only carries
/// the constructor identity and its `byte_0x44` selector into the live row.
pub(super) const POSSESSION_TIERED_PROJECTILE_MODEL: u8 = 17;
pub(super) const POSSESSION_TIERED_PROJECTILE_ACTION: u8 = 18;

impl PossessionProjectileRow {
    /// Guidance and contacts must agree on the current flyer's volume.
    pub(crate) fn contact_shape(model: u8) -> crate::combat::area::Shape {
        crate::combat::area::Shape {
            vertical_offset: POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET,
            half_width: POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
            half_depth: POSSESSION_PROJECTILE_COLLISION_HALF_WIDTH,
            half_height: if model == POSSESSION_TIERED_PROJECTILE_MODEL {
                2 * POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET
            } else {
                POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT
            },
        }
    }
}

pub(super) const fn possession_source_byte_0x44(physical_tier: u8) -> u8 {
    match physical_tier {
        0 => 12,
        1 => 54,
        2 => 69,
        _ => 0,
    }
}
/// `sub_112D0` scans the source effect's complete five-by-five map-cell
/// square when model 12 has pitch 512: Y is the outer source loop and X the
/// inner loop.
pub(super) const POSSESSION_IMPACT_SEARCH_OFFSETS: [(i8, i8); 25] = [
    (-2, -2),
    (-1, -2),
    (0, -2),
    (1, -2),
    (2, -2),
    (-2, -1),
    (-1, -1),
    (0, -1),
    (1, -1),
    (2, -1),
    (-2, 0),
    (-1, 0),
    (0, 0),
    (1, 0),
    (2, 0),
    (-2, 1),
    (-1, 1),
    (0, 1),
    (1, 1),
    (2, 1),
    (-2, 2),
    (-1, 2),
    (0, 2),
    (1, 2),
    (2, 2),
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PossessionStep {
    pub live: bool,
    pub(super) pending_basic: bool,
    pub(super) pending_contact: Option<u16>,
    pub(super) pending_tiered_contact: Option<u16>,
    pub direct_hit_owner: Option<u16>,
    pub accuracy: Option<(u16, bool)>,
    pub secondary_accuracy: Option<(u16, bool)>,
}

impl PossessionStep {
    pub(super) const fn live(live: bool) -> Self {
        Self {
            live,
            pending_basic: false,
            pending_contact: None,
            pending_tiered_contact: None,
            direct_hit_owner: None,
            accuracy: None,
            secondary_accuracy: None,
        }
    }
}

impl WorldObjectState {
    /// Source `sub_69900`: allocate the ordinary tier-0 class-9/model-1
    /// flyer. The caller deliberately performs the holder's expenditure and
    /// decrement independently, because source does both even when this
    /// allocation cannot obtain an arena row.
    pub fn spawn_possession_projectile(
        &mut self,
        launch_position: Position,
        source_id_entity_index: u16,
        holder_entity_index: u16,
        yaw: i16,
        pitch: i16,
        player_speed: i16,
        axis_position: Position,
    ) -> Option<u16> {
        self.spawn_possession_projectile_with_physical_tier(
            launch_position,
            source_id_entity_index,
            holder_entity_index,
            yaw,
            pitch,
            player_speed,
            axis_position,
            0,
        )
    }

    /// Source `sub_69640`'s constructor split: physical tier zero follows
    /// `sub_69900`, while tiers one and two allocate class-9/model-17,
    /// action-18 rows and carry the pinned byte-0x44 selector (54/69).
    /// Allocation remains transactional with the existing map-link and RNG
    /// setup, so a failed row cannot publish an audio receipt upstream.
    pub fn spawn_possession_projectile_with_physical_tier(
        &mut self,
        launch_position: Position,
        source_id_entity_index: u16,
        holder_entity_index: u16,
        yaw: i16,
        pitch: i16,
        player_speed: i16,
        axis_position: Position,
        physical_tier: u8,
    ) -> Option<u16> {
        self.spawn_possession_projectile_with_source_payload(
            launch_position,
            source_id_entity_index,
            holder_entity_index,
            yaw,
            pitch,
            player_speed,
            axis_position,
            physical_tier.min(2),
            0,
            0,
            crate::level_definition::POSSESSION_PROPERTIES,
        )
    }

    /// Source row life chooses the projectile and selector independently of
    /// the physical tier; the subspell scalar becomes the auxiliary radius.
    pub fn spawn_possession_projectile_with_source_payload(
        &mut self,
        launch_position: Position,
        source_id_entity_index: u16,
        holder_entity_index: u16,
        yaw: i16,
        pitch: i16,
        player_speed: i16,
        axis_position: Position,
        source_life: u8,
        source_subspell_index: u16,
        source_mana: i32,
        properties: crate::level_definition::PossessionProperties,
    ) -> Option<u16> {
        if source_life > 3 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        self.initialize_possession_projectile_with_source_payload(
            source_entity_index,
            launch_position,
            source_id_entity_index,
            holder_entity_index,
            yaw,
            pitch,
            player_speed,
            axis_position,
            source_life,
            source_subspell_index,
            source_mana,
            properties,
        )
    }

    /// Initialize the family constructor in the SourceArena's allocated
    /// address, after the caller has resolved any replaced parent record.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn initialize_possession_projectile_with_source_payload(
        &mut self,
        source_entity_index: u16,
        launch_position: Position,
        source_id_entity_index: u16,
        holder_entity_index: u16,
        yaw: i16,
        pitch: i16,
        player_speed: i16,
        axis_position: Position,
        source_life: u8,
        source_subspell_index: u16,
        source_mana: i32,
        properties: crate::level_definition::PossessionProperties,
    ) -> Option<u16> {
        debug_assert!(source_life <= 3);
        let tiered = source_life != 0;
        let entity_rng = self.new_event_rng(source_entity_index);
        let projectile = PossessionProjectileRow {
            source_entity_index,
            entity_rng,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            source_id_entity_index,
            holder_entity_index,
            source_class: POSSESSION_PROJECTILE_CLASS,
            source_model: if tiered {
                POSSESSION_TIERED_PROJECTILE_MODEL
            } else {
                POSSESSION_PROJECTILE_MODEL
            },
            action: if tiered {
                POSSESSION_TIERED_PROJECTILE_ACTION
            } else {
                POSSESSION_PROJECTILE_ACTION
            },
            output_class: POSSESSION_IMPACT_CLASS,
            // The source's byte-0x44 selector is the constructor's second
            // subtype argument. The existing Level2 row exposes that field
            // as `output_model`; tier zero therefore retains the old model-12
            // value while tiered rows retain 54/69 for downstream dispatch.
            output_model: possession_source_byte_0x44(source_life),
            source_mana,
            source_dword_10: if tiered {
                i32::from(source_subspell_index)
                    .wrapping_shl(8)
                    .wrapping_mul(i32::from(source_subspell_index).wrapping_shl(8))
            } else {
                200
            },
            target_source_entity_index: 0,
            acquisition_attempted: false,
            threat_accounted: false,
            position: launch_position,
            axis_position,
            yaw: yaw & 0x07ff,
            pitch: pitch & 0x07ff,
            roll: 0,
            fov: 0,
            actual_speed: properties.projectile_speed.wrapping_add(player_speed),
            minimum_speed: properties.projectile_speed,
            life: properties.projectile_lifetime,
            max_life: properties.projectile_lifetime,
            phase: 0,
            active: true,
        };
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: launch_position.x,
                y: launch_position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.possession_projectiles.push(projectile);
        Some(source_entity_index)
    }

    pub(crate) fn initialize_possession_effect(
        &mut self,
        source_entity_index: u16,
        projectile: PossessionProjectileRow,
    ) -> Option<u16> {
        self.initialize_possession_effect_model(
            source_entity_index,
            projectile,
            projectile.output_model,
        )
    }

    pub(crate) fn initialize_possession_effect_model(
        &mut self,
        source_entity_index: u16,
        projectile: PossessionProjectileRow,
        model: u8,
    ) -> Option<u16> {
        let entity_rng = self.new_event_rng(source_entity_index);
        let effect = PossessionEffect {
            source_entity_index,
            entity_rng,
            source_id_entity_index: projectile.source_id_entity_index,
            projectile_entity_index: projectile.source_entity_index,
            source_class: projectile.output_class,
            source_model: model,
            action: if model == 70 {
                77
            } else {
                POSSESSION_IMPACT_ACTION
            },
            position: projectile.position,
            yaw: projectile.yaw,
            pitch: projectile.pitch,
            life: POSSESSION_IMPACT_LIFE,
            max_life: POSSESSION_IMPACT_LIFE,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            source_dword_10: 0,
            phase: source_entity_index as u8,
            active: true,
        };
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: effect.position.x,
                y: effect.position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, Some(entity_rng));
            return None;
        }
        self.source_rng.insert(source_entity_index, entity_rng);
        self.possession_effects.push(effect);
        Some(source_entity_index)
    }

    /// Compute the source callback's guidance, movement and initial terrain
    /// clamp without mutating the row. Collision-frame construction uses the
    /// same calculation so it visits only the cells the callback will scan.
    pub(crate) fn possession_projectile_moved(
        &self,
        source_slot: u16,
        terrain: &SessionTerrain,
        houses: &[HouseState],
        house_guidance_slots: &[u16],
        entities: &[EntitySnapshot],
        current_guidance: Option<Option<Position>>,
        acquisition_candidates: Option<&[(u16, Position)]>,
    ) -> Option<PossessionProjectileRow> {
        let mut moved = *self.possession_projectiles.iter().find(|projectile| {
            projectile.active && projectile.source_entity_index == source_slot
        })?;

        // `CastPosses_65F60` resolves word_0x96 on entry. A sentinel target
        // permits exactly one `sub_67CB0` attempt; success copies roll/fov
        // directly into yaw/pitch before movement. A pre-existing relation
        // instead runs `sub_65610`, refreshing desired angles and capping both
        // turns by descriptor-2's 0x71 source limit.
        if moved.target_source_entity_index == 0 {
            if !moved.acquisition_attempted {
                moved.acquisition_attempted = true;
                let target = acquisition_candidates.map_or_else(
                    || {
                        possession_guidance_target(
                            &self.spheres,
                            &self.possession_guidance_source_slots,
                            houses,
                            house_guidance_slots,
                            entities,
                            moved,
                        )
                    },
                    |candidates| {
                        let mut best = None;
                        let mut best_score = u32::MAX;
                        for &(slot, top) in candidates {
                            if let Some(score) =
                                projectile_target_score(moved.position, moved.yaw, moved.pitch, top)
                                && score < best_score
                            {
                                best = Some((slot, top));
                                best_score = score;
                            }
                        }
                        best
                    },
                );
                if let Some((target_source_entity_index, target_top)) = target {
                    moved.target_source_entity_index = target_source_entity_index;
                    (moved.roll, moved.fov) =
                        projectile_guidance_angles(moved.position, target_top);
                    moved.yaw = moved.roll;
                    moved.pitch = moved.fov;
                }
            }
        } else if let Some(target_top) = current_guidance.unwrap_or_else(|| {
            possession_guidance_relation(
                &self.spheres,
                houses,
                &self.possession_projectiles,
                &self.possession_guidance_stale_records,
                moved.target_source_entity_index,
            )
        }) {
            (moved.roll, moved.fov) = projectile_guidance_angles(moved.position, target_top);
            moved.yaw = moved.yaw.wrapping_add(turn_toward(
                moved.yaw,
                moved.roll,
                PROJECTILE_ACQUISITION_ANGLE,
            )) & 0x07ff;
            moved.pitch = moved.pitch.wrapping_add(turn_toward(
                moved.pitch,
                moved.fov,
                PROJECTILE_ACQUISITION_ANGLE,
            )) & 0x07ff;
        }
        crate::move_entity(
            &mut moved.position,
            moved.yaw,
            moved.pitch,
            moved.actual_speed,
        );
        moved.phase = moved.phase.wrapping_add(1);
        let ground = terrain.ground_height(moved.position);
        if ground > moved.position.z {
            moved.position.z = ground;
        }
        if moved.source_model != POSSESSION_TIERED_PROJECTILE_MODEL
            && let Some(ceiling) = terrain.ceiling_height(moved.position)
        {
            let limit = ceiling.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT);
            if limit < moved.position.z {
                moved.position.z = limit;
            }
        }
        Some(moved)
    }

    pub(crate) fn advance_possession_projectile_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
        houses: &[HouseState],
        house_guidance_slots: &[u16],
        entities: &[EntitySnapshot],
        frame: Option<&crate::native_world::source_target::PossessionCollisionFrame>,
    ) -> PossessionStep {
        let Some(projectile_index) = self.possession_projectiles.iter().position(|projectile| {
            projectile.active && projectile.source_entity_index == source_slot
        }) else {
            return PossessionStep::live(false);
        };
        let Some(mut moved) = self.possession_projectile_moved(
            source_slot,
            terrain,
            houses,
            house_guidance_slots,
            entities,
            frame.map(|frame| frame.guidance),
            frame.map(|frame| frame.acquisition_candidates.as_slice()),
        ) else {
            return PossessionStep::live(false);
        };

        if moved.source_model == POSSESSION_TIERED_PROJECTILE_MODEL {
            return self.finish_tiered_possession_move(
                projectile_index,
                moved,
                terrain,
                houses,
                frame,
            );
        }

        // `CastPosses_65F60` strictly clamps the flyer before its `sub_108B0`
        // scan. These constraints only choose the scan position: an ordinary
        // initial clamp is not a model-12 impact and equality is not contact.
        let ground_height = terrain.ground_height(moved.position);
        let cave_limit = terrain
            .ceiling_height(moved.position)
            .map(|ceiling_height| {
                ceiling_height.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT)
            });

        let target = self.possession_contact_target(moved, houses, frame);
        if let Some((target_slot, target_top)) = target {
            moved.position = target_top;
            self.possession_projectiles[projectile_index] = moved;
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: moved.position.x,
                y: moved.position.y,
            });
            return PossessionStep {
                pending_basic: true,
                pending_contact: Some(target_slot),
                ..PossessionStep::live(true)
            };
        }

        // A source-ordered clamp normally makes both strict comparisons false.
        // Recheck them after the miss because a representable ground/ceiling
        // conflict can leave the second clamp outside the first bound. Only
        // that still-violated state, or signed lifetime expiry, reaches model 12.
        let terminal = if ground_height > moved.position.z
            || cave_limit.is_some_and(|limit| limit < moved.position.z)
        {
            true
        } else {
            moved.life = moved.life.wrapping_sub(1);
            moved.life < 0
        };
        self.possession_projectiles[projectile_index] = moved;
        let _ = self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: source_slot,
            active: true,
            x: moved.position.x,
            y: moved.position.y,
        });
        if terminal {
            return PossessionStep {
                pending_basic: true,
                ..PossessionStep::live(true)
            };
        }
        PossessionStep::live(true)
    }

    pub(crate) fn possession_contact_target(
        &self,
        projectile: PossessionProjectileRow,
        houses: &[HouseState],
        frame: Option<&crate::native_world::source_target::PossessionCollisionFrame>,
    ) -> Option<(u16, Position)> {
        let Some(frame) = frame else {
            return first_possession_target(&self.map_chains, &self.spheres, houses, projectile);
        };
        let flyer = PossessionProjectileRow::contact_shape(projectile.source_model);
        for slot in source_map_search_slots(
            &self.map_chains,
            projectile.position,
            &POSSESSION_PROJECTILE_SEARCH_OFFSETS,
        ) {
            let Some(target) = frame.targets.iter().find(|target| target.slot == slot) else {
                continue;
            };
            let shape = target.shape;
            let dx = i32::from(
                projectile
                    .position
                    .x
                    .wrapping_sub(target.position.x)
                    .cast_signed(),
            )
            .abs();
            let dy = i32::from(
                projectile
                    .position
                    .y
                    .wrapping_sub(target.position.y)
                    .cast_signed(),
            )
            .abs();
            let dz = (i32::from(projectile.position.z) + i32::from(flyer.vertical_offset)
                - i32::from(target.position.z)
                - i32::from(shape.vertical_offset))
            .abs();
            if dx < i32::from(flyer.half_width) + i32::from(shape.half_width)
                && dy < i32::from(flyer.half_depth) + i32::from(shape.half_depth)
                && dz < i32::from(flyer.half_height) + i32::from(shape.half_height)
            {
                return Some((
                    slot,
                    Position {
                        z: target.position.z.wrapping_add(if target.model == 2 {
                            0
                        } else {
                            shape.vertical_offset
                        }),
                        ..target.position
                    },
                ));
            }
        }
        None
    }

    /// `sub_674C0` tests a ground-clamped position before checking the cave
    /// ceiling. Only a target contact creates descendants; terminal terrain
    /// and lifetime hide the flyer without constructing anything.
    pub(crate) fn finish_tiered_possession_move(
        &mut self,
        projectile_index: usize,
        mut moved: PossessionProjectileRow,
        terrain: &SessionTerrain,
        houses: &[HouseState],
        frame: Option<&crate::native_world::source_target::PossessionCollisionFrame>,
    ) -> PossessionStep {
        const HALF_HEIGHT: i16 = 2 * POSSESSION_PROJECTILE_COLLISION_VERTICAL_OFFSET;
        let contact = self.possession_contact_target(moved, houses, frame);
        let terminal = if let Some((_, position)) = contact {
            moved.position = position;
            true
        } else {
            let ground = terrain.ground_height(moved.position);
            let ceiling = terrain
                .ceiling_height(moved.position)
                .map(|z| z.wrapping_sub(HALF_HEIGHT));
            let boundary = if ground > moved.position.z {
                Some(ground)
            } else {
                ceiling.filter(|z| moved.position.z > *z)
            };
            if let Some(boundary) = boundary {
                moved.position.z = boundary;
                true
            } else {
                moved.life = moved.life.wrapping_sub(1);
                moved.life < 0
            }
        };
        if terminal {
            moved.active = false;
        }
        self.possession_projectiles[projectile_index] = moved;
        let _ = self.map_chains.sync_entity(RenderableMapSeed {
            entity_index: moved.source_entity_index,
            active: true,
            x: moved.position.x,
            y: moved.position.y,
        });
        PossessionStep {
            pending_tiered_contact: contact.map(|(slot, _)| slot),
            ..PossessionStep::live(moved.active)
        }
    }

    pub(crate) fn initialize_possession_attraction(
        &mut self,
        slot: u16,
        projectile: PossessionProjectileRow,
    ) {
        let rng = self
            .new_event_rng(slot)
            .wrapping_mul(9_377)
            .wrapping_add(9_439);
        self.mana_attraction_fields.push(ManaAttractionField {
            source_entity_index: slot,
            entity_rng: rng,
            authored_index: u16::MAX,
            position: projectile.position,
            radius_squared: projectile.source_dword_10 as u32,
            max_life: 128,
            life: 128,
            action: MANA_ATTRACTION_ACTION,
            active: true,
        });
        self.source_phase_sidecars.insert(slot, slot as u8);
        self.source_rng.insert(slot, rng);
        self.source_owner
            .insert(slot, projectile.source_id_entity_index);
    }

    /// Source `PossesHitMana_320E0`: every live model-12 callback walks its
    /// complete map-search square and writes every qualifying mana/House
    /// mailbox through strict overlap, then advances phase and applies the
    /// signed `life-- < 0` terminal test.
    pub fn step_possession_effect_slot(
        &mut self,
        source_slot: u16,
        houses: &mut HouseFamily,
    ) -> bool {
        self.step_possession_effect_slot_with_entities(source_slot, houses, None)
    }

    pub(crate) fn step_possession_effect_slot_with_entities(
        &mut self,
        source_slot: u16,
        houses: &mut HouseFamily,
        mut entities: Option<&mut [EntitySnapshot]>,
    ) -> bool {
        let Some(effect_index) = self
            .possession_effects
            .iter()
            .position(|effect| effect.active && effect.source_entity_index == source_slot)
        else {
            return false;
        };
        let mut effect = self.possession_effects[effect_index];
        effect.source_dword_10 = effect.source_dword_10.wrapping_add(1);
        effect.phase = effect.phase.wrapping_add(1);
        let terminal = effect.life < 0;
        if !terminal {
            for candidate_slot in crate::renderable_map_chain::search::source_map_search_slots(
                &self.map_chains,
                effect.position,
                &POSSESSION_IMPACT_SEARCH_OFFSETS,
            ) {
                // Model22 is an imported fixed-address family. Its scheduled
                // callback reads this very mailbox and propagates ownership
                // through the linked creature, including child contacts.
                if self.live_arena_kind(candidate_slot).is_none()
                    && let Some(actor) = entities
                        .as_deref_mut()
                        .and_then(|rows| rows.get_mut(usize::from(candidate_slot)))
                    && actor.active
                    && matches!((actor.class, actor.model), (5, 22) | (10, 57))
                    && actor.control_flags & 8 != 0
                    && actor.record[60] & 2 != 0
                    && actor.source_id != effect.source_id_entity_index
                {
                    let axis = |offset| {
                        i16::from_le_bytes([actor.record[offset], actor.record[offset + 1]])
                    };
                    let dx = i32::from(
                        effect
                            .position
                            .x
                            .wrapping_sub(actor.position.x)
                            .cast_signed(),
                    )
                    .abs();
                    let dy = i32::from(
                        effect
                            .position
                            .y
                            .wrapping_sub(actor.position.y)
                            .cast_signed(),
                    )
                    .abs();
                    let dz = (i32::from(effect.position.z)
                        + i32::from(POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET)
                        - i32::from(actor.position.z)
                        - i32::from(axis(86)))
                    .abs();
                    if dx < i32::from(POSSESSION_IMPACT_COLLISION_HALF_WIDTH) + i32::from(axis(88))
                        && dy
                            < i32::from(POSSESSION_IMPACT_COLLISION_HALF_WIDTH)
                                + i32::from(axis(90))
                        && dz
                            < i32::from(POSSESSION_IMPACT_COLLISION_HALF_HEIGHT)
                                + i32::from(axis(92))
                    {
                        #[cfg(test)]
                        let before_amount = u32::from_le_bytes(
                            actor.record[104..108]
                                .try_into()
                                .expect("Possession amount word"),
                        );
                        #[cfg(test)]
                        let before_possessor = u16::from_le_bytes(
                            actor.record[108..110]
                                .try_into()
                                .expect("Possession owner word"),
                        );
                        actor.record[104..108]
                            .copy_from_slice(&u32::from(effect.source_model == 70).to_le_bytes());
                        actor.record[108..110]
                            .copy_from_slice(&effect.source_id_entity_index.to_le_bytes());
                        #[cfg(test)]
                        POSSESSION_TRACE.with(|trace| {
                            if let Some(trace) = trace.borrow_mut().as_mut() {
                                trace.push(PossessionSourceReceipt::MailboxWrite {
                                    effect: crate::campaign::source_arena::SourceEntityHandle {
                                        source_slot,
                                        generation: self.slot_generation(source_slot),
                                    },
                                    target: crate::campaign::source_arena::SourceEntityHandle {
                                        source_slot: candidate_slot,
                                        generation: self.slot_generation(candidate_slot),
                                    },
                                    source_id: effect.source_id_entity_index,
                                    before_amount,
                                    before_possessor,
                                    amount: u32::from_le_bytes(
                                        actor.record[104..108]
                                            .try_into()
                                            .expect("written Possession amount word"),
                                    ),
                                    possessor: u16::from_le_bytes(
                                        actor.record[108..110]
                                            .try_into()
                                            .expect("written Possession owner word"),
                                    ),
                                });
                            }
                        });
                    }
                }
                if let Some(marker) = self.player_death_markers.iter_mut().find(|marker| {
                    marker.source_entity_index == candidate_slot
                        && marker.active
                        && marker.control_flags & 8 != 0
                        && marker.byte_38 & 2 != 0
                        && marker.source_entity_index != effect.source_id_entity_index
                }) && let Some(raw) = entities
                    .as_deref()
                    .and_then(|rows| rows.get(usize::from(candidate_slot)))
                {
                    let axis =
                        |offset| i16::from_le_bytes([raw.record[offset], raw.record[offset + 1]]);
                    let dx = i32::from(
                        effect
                            .position
                            .x
                            .wrapping_sub(marker.position.x)
                            .cast_signed(),
                    )
                    .abs();
                    let dy = i32::from(
                        effect
                            .position
                            .y
                            .wrapping_sub(marker.position.y)
                            .cast_signed(),
                    )
                    .abs();
                    let dz = (i32::from(effect.position.z)
                        + i32::from(POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET)
                        - i32::from(marker.position.z)
                        - i32::from(axis(86)))
                    .abs();
                    if dx < i32::from(POSSESSION_IMPACT_COLLISION_HALF_WIDTH) + i32::from(axis(88))
                        && dy
                            < i32::from(POSSESSION_IMPACT_COLLISION_HALF_WIDTH)
                                + i32::from(axis(90))
                        && dz
                            < i32::from(POSSESSION_IMPACT_COLLISION_HALF_HEIGHT)
                                + i32::from(axis(92))
                    {
                        marker.pending_possession_owner = effect.source_id_entity_index;
                        marker.pending_possession_payload = u32::from(effect.source_model == 70);
                    }
                }
                // `sub_112D0(..., 0)` writes the source possession mailbox;
                // action52 consumes it on its own ordinary cursor visit.
                if let Some(house) = houses.houses().iter().find(|house| {
                    house.entity_index == candidate_slot
                        && house.active
                        && house.control_flags & 8 != 0
                        && !house.parameter.possession_blocked()
                        && house.source_id != effect.source_id_entity_index
                }) && possession_house_overlap(
                    house,
                    effect.position,
                    POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                    POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                    POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                ) {
                    houses
                        .submit_possession(
                            candidate_slot,
                            effect.source_id_entity_index,
                            u32::from(effect.source_model == 70),
                        )
                        .expect("eligible live House accepts ordinary Possession mailbox");
                }
                let Some(sphere_index) = self.spheres.iter().position(|sphere| {
                    sphere.active
                        && !sphere.pending_delete
                        && sphere.control_flags & 8 != 0
                        && sphere.source_entity_index == candidate_slot
                        && u16::try_from(sphere.id).ok() != Some(effect.source_id_entity_index)
                }) else {
                    continue;
                };
                let sphere = self.spheres[sphere_index];
                if sphere.overlaps_source_axes(
                    effect.position,
                    POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                    POSSESSION_IMPACT_COLLISION_HALF_WIDTH,
                    POSSESSION_IMPACT_COLLISION_VERTICAL_OFFSET,
                    POSSESSION_IMPACT_COLLISION_HALF_HEIGHT,
                ) {
                    #[cfg(test)]
                    let before_amount = sphere.incoming_possession_payload;
                    #[cfg(test)]
                    let before_possessor = sphere.incoming_owner_entity_index;
                    let sphere = &mut self.spheres[sphere_index];
                    sphere.incoming_owner_entity_index = effect.source_id_entity_index;
                    sphere.incoming_possession_payload = u32::from(effect.source_model == 70);
                    #[cfg(test)]
                    let (amount, possessor) = (
                        sphere.incoming_possession_payload,
                        sphere.incoming_owner_entity_index,
                    );
                    #[cfg(test)]
                    POSSESSION_TRACE.with(|trace| {
                        if let Some(trace) = trace.borrow_mut().as_mut() {
                            trace.push(PossessionSourceReceipt::MailboxWrite {
                                effect: crate::campaign::source_arena::SourceEntityHandle {
                                    source_slot,
                                    generation: self.slot_generation(source_slot),
                                },
                                target: crate::campaign::source_arena::SourceEntityHandle {
                                    source_slot: candidate_slot,
                                    generation: self.slot_generation(candidate_slot),
                                },
                                source_id: effect.source_id_entity_index,
                                before_amount,
                                before_possessor,
                                amount,
                                possessor,
                            });
                        }
                    });
                }
            }
        }
        effect.life = effect.life.wrapping_sub(1);
        if terminal {
            effect.active = false;
        }
        self.possession_effects[effect_index] = effect;
        // `DisableEntityDrawing04_57F10` marks a row hidden but leaves its
        // map relation and arena slot intact until the next `UpdateEntities`
        // prologue.  `reclaim_possession_rows_at_source_boundary` alone
        // performs that unlink/release.
        effect.active
    }

    /// Source `UpdateEntities_57730` performs the later `sub_57F20` unlink
    /// and free before the next pass begins. Possession landing callbacks may
    /// clear their draw/live state during a pass, but their source slot is not
    /// reusable until this one narrowly scoped prologue sweep.
    pub(crate) fn reclaim_possession_rows_at_source_boundary(&mut self) {
        let reclaimed_projectiles = self
            .possession_projectiles
            .iter()
            .filter(|projectile| !projectile.active)
            .map(|projectile| {
                (
                    projectile.source_entity_index,
                    projectile.entity_rng,
                    projectile.position,
                )
            })
            .collect::<Vec<_>>();
        self.possession_projectiles
            .retain(|projectile| projectile.active);
        for (slot, entity_rng, position) in reclaimed_projectiles {
            self.possession_guidance_stale_records
                .insert(slot, position);
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }

        let reclaimed_effects = self
            .possession_effects
            .iter()
            .filter(|effect| !effect.active)
            .map(|effect| (effect.source_entity_index, effect.entity_rng))
            .collect::<Vec<_>>();
        self.possession_effects.retain(|effect| effect.active);
        for (slot, entity_rng) in reclaimed_effects {
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(entity_rng));
        }
    }
}
