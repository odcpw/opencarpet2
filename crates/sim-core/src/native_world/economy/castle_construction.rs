//! Castle placement, construction sites and root initialization.

use crate::native_world::*;
use std::collections::BTreeMap;

/// `sub_11960` runs before the construction-site refusal. Only the
/// frozen source model45 list is eligible; ordinary destruction/reclaim
/// remains the building owner's following scheduled work.
pub(crate) fn begin_construction(
    houses: &mut HouseFamily,
    arena: &mut crate::campaign::source_arena::SourceArena,
    castle_slot: u16,
    model45_slots: &[u16],
) -> std::result::Result<usize, String> {
    let Some(castle) = arena
        .objects
        .castle_at(castle_slot)
        .copied()
        .filter(|root| root.action == 5 && root.build_state == 0)
    else {
        return Ok(0);
    };
    let (pitch, roll) = castle_shift_axes(castle.level.wrapping_add(1));
    let mut killed = 0;
    for &slot in model45_slots {
        let context = crate::native_world::source_target::Context {
            houses: Some(&*houses),
            ..Default::default()
        };
        let Some(target) = crate::native_world::source_target::read(arena, context, slot)?
        else {
            continue;
        };
        if (target.class, target.model) != (10, 45) {
            continue;
        }
        let Some(shape) = target.collision else {
            return Err(format!(
                "Castle constructor model45 slot {slot} lacks source shifts"
            ));
        };
        let dx = i32::from(target.position.x.wrapping_sub(castle.position.x) as i16).abs();
        let dy = i32::from(target.position.y.wrapping_sub(castle.position.y) as i16).abs();
        if dx > i32::from(shape.half_width) + i32::from(pitch)
            || dy > i32::from(shape.half_depth) + i32::from(roll)
        {
            continue;
        }
        if let Some(house) = houses
            .house_mut(slot)
            .filter(|house| house.source_retained())
        {
            house.life = -1;
            house.parameter.destruction_successor = 0;
        } else if let Some(building) = arena
            .objects
            .authored_model45
            .iter_mut()
            .find(|row| row.source_entity_index == slot && row.active)
        {
            building.life = -1;
            building.font_type_index = 0;
        } else if let Some(raw) = arena
            .entities
            .get_mut(usize::from(slot))
            .filter(|row| row.class == 10 && row.model == 45)
        {
            raw.set_life(-1);
            raw.font_type_index = 0;
            raw.record[65] = 0;
        } else {
            return Err(format!("Castle constructor lost model45 slot {slot}"));
        }
        killed += 1;
    }
    arena.objects.restore_castle_site_shifts(castle_slot);
    Ok(killed)
}

impl crate::campaign::source_arena::SourceArena {
    /// `sub_14E10` constructs through NewEvent's fixed raw/typed replacement
    /// cursor. Retirement and old-cell publication precede the rival's tail.
    pub(crate) fn allocate_ai_castle_root_seed(
        &mut self,
        position: Position,
        owner_entity_index: u16,
        source_id: u16,
        terrain: &mut SessionTerrain,
    ) -> Option<CastleState> {
        let footprint = self.objects.castle_stage_footprints.get(&1)?;
        let (root_position, anchor) = castle_root_positions(terrain, footprint, position);
        let slot = self.allocate_source_slot_with_terrain(terrain)?;
        // The fallback cursor retires its previous class; this typed
        // constructor also needs NewEvent's fresh zeroed fixed packet.
        self.retire_previous_source_projection(slot);
        let rng = self.objects.new_event_rng(slot);
        self.objects.source_rng.insert(slot, rng);
        self.objects.install_castle_root(
            slot,
            root_position,
            anchor,
            owner_entity_index,
            true,
            false,
            false,
        )?;
        self.objects.castle_at_mut(slot)?.source_id_entity_index = source_id;
        self.objects.link_castle_owner(owner_entity_index, slot);
        crate::world::effects::sync_position(self, terrain, slot, root_position, true, false)
            .expect("allocated AI Castle has a valid fixed map slot");
        self.objects.castle_at(slot).copied()
    }
}

impl WorldObjectState {
    pub fn build_castle(
        &mut self,
        position: Position,
        owner_entity_index: u16,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        let mut root_position = position;
        root_position.z = terrain.ground_height(root_position);
        self.build_castle_at(
            root_position,
            root_position,
            owner_entity_index,
            false,
            true,
        )
    }

    /// Build a Castle from the source projectile placement path, retaining
    /// the snapped root position and BUILD-derived construction anchor. This
    /// is the production entry point when the owner BUILD
    /// footprint is available from the validated cache.
    pub fn build_castle_with_footprint(
        &mut self,
        projectile_position: Position,
        owner_entity_index: u16,
        footprint: &CastleBuildFootprint,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        self.build_castle_with_footprint_mode(
            projectile_position,
            owner_entity_index,
            footprint,
            true,
            terrain,
        )
    }

    pub(crate) fn build_castle_with_footprint_mode(
        &mut self,
        projectile_position: Position,
        owner_entity_index: u16,
        footprint: &CastleBuildFootprint,
        emit_built_event: bool,
        terrain: &SessionTerrain,
    ) -> Option<u16> {
        if footprint.index != 1 {
            return None;
        }
        let (root_position, construction_anchor) =
            castle_root_positions(terrain, footprint, projectile_position);
        let castle_slot = self.build_castle_at(
            root_position,
            construction_anchor,
            owner_entity_index,
            true,
            emit_built_event,
        );
        if castle_slot.is_some() {
            self.castle_footprint = Some(footprint.clone());
            self.castle_stage_footprints
                .insert(footprint.index, footprint.clone());
        }
        castle_slot
    }

    /// Bind one preserved DATA_BUILD00DATTAB record for later
    /// `RemoveCastleStage_385C0` calls.  The stage byte is intentionally
    /// separate from the stage-one construction convenience field.
    pub fn set_castle_stage_footprint(
        &mut self,
        stage: u8,
        footprint: CastleBuildFootprint,
    ) -> bool {
        let (expected_width, expected_height) = castle_removal_dimensions(stage);
        if !(1..=7).contains(&stage)
            || footprint.index != stage
            || (footprint.width, footprint.height) != (expected_width, expected_height)
        {
            return false;
        }
        self.castle_stage_footprints.insert(stage, footprint);
        true
    }

    #[must_use]
    pub(crate) fn has_castle_stage_footprint(&self, stage: u8) -> bool {
        self.castle_stage_footprints.contains_key(&stage)
    }

    /// Toggle only layouts supplied in addition to this package's own data.
    /// Historical replay uses the old collector arbitration until its boundary.
    pub(crate) fn set_castle_replay_rules(
        &mut self,
        supplemental: &BTreeMap<u8, CastleBuildFootprint>,
        historical_targets: bool,
        historical_layouts: bool,
    ) {
        self.historical_castle_economy = historical_targets;
        for (&stage, footprint) in supplemental {
            if historical_layouts {
                self.castle_stage_footprints.remove(&stage);
            } else {
                self.castle_stage_footprints.insert(stage, footprint.clone());
            }
        }
    }

    pub(crate) fn install_castle_root(
        &mut self,
        source_entity_index: u16,
        position: Position,
        anchor_position: Position,
        owner_entity_index: u16,
        source_constructor: bool,
        emit_built_event: bool,
        sync_map: bool,
    ) -> Option<u16> {
        let slot_generation = self.slot_generation(source_entity_index);
        let owner_slot_generation = self.slot_generation(owner_entity_index);
        self.castle.push(CastleState {
            source_entity_index,
            slot_generation,
            owner_slot_generation,
            // The source Castle root stores the owning player's logical
            // entity id in id_0x1A; the arena slot remains separate.
            source_id_entity_index: owner_entity_index,
            player_entity_index: if source_constructor {
                0
            } else {
                owner_entity_index
            },
            source_class: crate::spells::castle::source::CASTLE_ROOT_CLASS,
            source_model: crate::spells::castle::source::CASTLE_ROOT_MODEL,
            source_byte_38: 33,
            source_particle_parameter: crate::spells::castle::source::CASTLE_ROOT_RENDER_INDEX,
            owner_entity_index,
            position,
            source_yaw: 0,
            source_roll: 0,
            anchor_position,
            life: if source_constructor {
                crate::spells::castle::source::CASTLE_ROOT_CONSTRUCTOR_LIFE
            } else {
                CASTLE_STAGE_ONE_LIFE
            },
            max_life: if source_constructor {
                crate::spells::castle::source::CASTLE_ROOT_CONSTRUCTOR_LIFE
            } else {
                CASTLE_STAGE_ONE_LIFE
            },
            mana: 0,
            mana_capacity: if source_constructor {
                0
            } else {
                CASTLE_STAGE_ONE_MANA_CAPACITY
            },
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            killer_entity_index: 0,
            control_flags: 0,
            timer: 0,
            phase: source_entity_index as u8,
            action: if source_constructor { 5 } else { 4 },
            build_state: if source_constructor { 0 } else { 4 },
            level: if source_constructor { 0 } else { 1 },
            construction_slot: 0,
            defense_slot: 0,
            construction_model: 0,
            construction_action: 0,
            construction_control_flags: 0,
            construction_parent_slot: 0,
            construction_owner_entity_index: 0,
            construction_id: 0,
            construction_position: Position::default(),
            defense_model: 0,
            defense_action: 0,
            defense_control_flags: 0,
            defense_parent_slot: 0,
            defense_owner_entity_index: 0,
            defense_id: 0,
            defense_position: Position::default(),
            child_chain_slots: [0; 2],
            child_chain_models: [0; 2],
            child_chain_active: [false; 2],
            controller_chain_slots: [0; 8],
            controller_chain_count: 0,
            controller_chain_head: 0,
            controller_chain_tail: 0,
            shift_pitch: castle_shift_axes(if source_constructor { 0 } else { 1 }).0,
            shift_roll: castle_shift_axes(if source_constructor { 0 } else { 1 }).1,
            shift_yaw: 0,
            shift_fov: 256,
            source_word_2e: 0,
            source_word_30: 0,
            source_word_7c: 0,
            source_word_80: 0,
            upgrade_holder_clear_pending: false,
            defender_slots: [0; 3],
            defender_count: 0,
            defender_total_mana: 0,
            defender_total_max_mana: 0,
            defender_target_spheres: [0; 3],
            auxiliary_slots: [0; 34],
            auxiliary_count: 0,
            auxiliary_cooldown: 0,
            auxiliary_positions: [Position::default(); 34],
            auxiliary_yaws: [0; 34],
            auxiliary_rolls: [0; 34],
            auxiliary_player_entity_indices: [0; 34],
            construction_child_active: false,
            defense_child_active: false,
            active: true,
        });
        if self.local_player_entity_index == 0 {
            self.local_player_entity_index = owner_entity_index;
        }
        if !source_constructor {
            self.link_castle_owner(owner_entity_index, source_entity_index);
        }
        if owner_entity_index == self.local_player_entity_index && !source_constructor {
            self.player_castle_entity_index = source_entity_index;
            self.player_castle_stage = 1;
            self.player_castle_aux_flags = 0;
        }
        if sync_map {
            self.map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: source_entity_index,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .expect("Castle root source slot fits the map chain");
        }
        if emit_built_event {
            self.events.push(EconomyEvent::CastleBuilt {
                source_entity_index,
                owner_entity_index,
            });
        }
        Some(source_entity_index)
    }

    /// PlayerEvents' first AI spawn, after its actual initial BUILD stamps.
    /// Counts are immutable level content; imported post-update Castle state
    /// never seeds this operation. The caller owns normal numeric dispatch.
    pub(crate) fn initialize_ai_castle_starting_stages(
        &mut self,
        castle_slot: u16,
        starting_stages: u8,
    ) -> std::result::Result<(), String> {
        let level = starting_stages
            .checked_sub(1)
            .ok_or_else(|| "initial Castle requires a positive authored stage count".to_owned())?;
        if level >= 8 {
            return Err(format!(
                "initial Castle authored stage {level} exceeds the source table"
            ));
        }
        let owner = self
            .castle_at(castle_slot)
            .filter(|castle| castle.action == 5 && castle.build_state == 0)
            .ok_or_else(|| format!("initial Castle source {castle_slot} is not a new constructor"))?
            .source_id_entity_index;
        let coefficient = self.castle_stage_coefficient_for_owner(owner, level);
        let (base_life, capacity) = castle_stage_stats(level);
        let max_life = base_life.wrapping_mul(i32::from(coefficient)) >> 8;
        let root = self
            .castle_at_mut(castle_slot)
            .expect("checked constructor remains installed");
        root.level = level;
        (root.shift_pitch, root.shift_roll) = castle_shift_axes(level);
        root.shift_yaw = -8192;
        root.shift_fov = 0x4000;
        // sub60780 leaves the constructor's life unchanged at stage0.
        if max_life != 0 {
            let debt = if root.life < 0 {
                root.life.wrapping_neg().min(max_life / 2)
            } else {
                0
            };
            root.max_life = max_life;
            root.life = max_life.wrapping_sub(debt);
        }
        root.mana_capacity = capacity;
        root.mana = capacity.clamp(0, 320000);
        Ok(())
    }

    /// Bind a terrain-only startup allocation to its validated immutable
    /// NewEvent address before its first callback. Storage remains owned by
    /// the temporary arena; no captured mutable state is adopted.
    pub(crate) fn bind_castle_startup_identity(
        &mut self,
        source_slot: u16,
        physical_slot: u16,
    ) -> std::result::Result<(), String> {
        let rng = self.new_event_rng(physical_slot);
        if let Some(root) = self.castle_at_mut(source_slot) {
            root.phase = physical_slot as u8;
        } else if let Some(child) = self.castle_children.iter_mut().find(|child| {
            child.active
                && child.source_entity_index == source_slot
                && child.source_class == 10
                && child.model == 42
                && child.action == 44
        }) {
            child.source_byte_3e = physical_slot as u8;
            child.entity_rng = rng;
        } else {
            return Err(format!(
                "Castle startup slot {source_slot} is not a root or BUILD child"
            ));
        }
        self.source_rng.insert(source_slot, rng);
        Ok(())
    }

    /// Transfer the source reset's Castle roots and in-flight construction
    /// children into the same arena used by newly cast Castles. Unsupported
    /// source shapes remain in the imported arena; they are not silently
    /// replaced by an invented empty defender/auxiliary list.
    pub(crate) fn adopt_imported_castles(
        &mut self,
        players: &[PlayerSnapshot],
        entities: &mut [EntitySnapshot],
    ) -> usize {
        let word = |row: &EntitySnapshot, at: usize| {
            u16::from_le_bytes([row.record[at], row.record[at + 1]])
        };
        // MCE1 retains a four-byte slot/active header before the source
        // entity. Castle state and timer are source words 0x2e and 0x30.
        let castle_state = |row: &EntitySnapshot| word(row, 4 + 0x2e);
        let castle_timer = |row: &EntitySnapshot| word(row, 4 + 0x30);
        let dword = |row: &EntitySnapshot, at: usize| {
            i32::from_le_bytes(
                row.record[at..at + 4]
                    .try_into()
                    .expect("source record word"),
            )
        };
        let axis = |row: &EntitySnapshot| Position {
            x: word(row, 158),
            y: word(row, 160),
            z: word(row, 162) as i16,
        };
        let mut candidates = Vec::new();
        for player in players {
            let relation = i16::from_le_bytes([player.record[42], player.record[43]]);
            let Ok(slot) = u16::try_from(relation) else {
                continue;
            };
            if slot == 0
                || player.entity_index == 0
                || self.castle_for_owner(player.entity_index).is_some()
            {
                continue;
            }
            let Some(root) = entities.get(usize::from(slot)).filter(|row| {
                row.active
                    && row.class == 3
                    && row.model == 2
                    && row.action == 5
                    && row.source_id == player.entity_index
                    && matches!(castle_state(row), 2 | 4)
                    && (1..=7).contains(&row.source_dword_10())
            }) else {
                continue;
            };
            // These owner arrays are not present in the compact export. Do
            // not discard live rows whose source relation cannot be restored.
            if entities.iter().any(|row| {
                row.active
                    && ((row.class == 3 && row.model == 3)
                        || (row.class == 5 && row.model == 15)
                        || (row.class == 10 && row.model == 79))
                    && (row.source_id == player.entity_index
                        || row.source_player_entity_index() == player.entity_index)
            }) {
                continue;
            }
            let children = entities
                .iter()
                .filter(|row| row.active && word(row, 44) == slot)
                .collect::<Vec<_>>();
            let child = match (castle_state(root), children.as_slice()) {
                (2, []) => None,
                (4, [row])
                    if row.class == 10
                        && row.model == 42
                        && row.action == 44
                        && row.source_id == player.entity_index =>
                {
                    Some((*row).clone())
                }
                _ => continue,
            };
            candidates.push((player.entity_index, root.clone(), child));
        }
        let mut adopted = 0;
        for (owner, root, child) in candidates {
            let slot = root.index;
            // A reset row starts at generation zero but is now owned by the
            // typed arena. Recording that generation prevents the baseline
            // mana row from surviving after this root is destroyed.
            self.slots.slot_generations.entry(slot).or_default();
            let _ = self.install_castle_root(
                slot,
                root.position,
                axis(&root),
                owner,
                true,
                false,
                false,
            );
            self.source_rng.insert(slot, root.entity_rng);
            self.source_owner.insert(slot, owner);
            let castle = self
                .castle_entry_mut(slot)
                .expect("imported Castle installed");
            castle.source_id_entity_index = root.source_id;
            castle.source_yaw = root.yaw;
            castle.source_roll = root.source_roll();
            castle.player_entity_index = root.source_player_entity_index();
            castle.source_byte_38 = root.record[60];
            castle.source_particle_parameter = word(&root, 94);
            castle.life = root.life;
            castle.max_life = root.max_life;
            castle.mana = root.mana;
            castle.mana_capacity = root.max_mana;
            castle.pending_damage = dword(&root, 98);
            castle.pending_attacker_entity_index = word(&root, 102);
            castle.killer_entity_index = word(&root, 40);
            castle.control_flags = root.control_flags;
            castle.phase = root.phase;
            castle.action = root.action;
            castle.build_state = castle_state(&root) as u8;
            castle.level = root.source_dword_10() as u8;
            castle.shift_yaw = root.array_yaw();
            castle.shift_pitch = root.array_pitch();
            castle.shift_roll = root.array_roll();
            castle.shift_fov = root.array_fov();
            castle.source_word_2e = castle_state(&root);
            castle.source_word_30 = castle_timer(&root);
            castle.timer = castle_timer(&root);
            castle.source_word_7c = word(&root, 128);
            castle.source_word_80 = word(&root, 132);
            if let Some(row) = child {
                let child_slot = row.index;
                castle.construction_slot = child_slot;
                castle.construction_model = row.model;
                castle.construction_action = row.action;
                castle.construction_control_flags = row.control_flags;
                castle.construction_parent_slot = slot;
                castle.construction_owner_entity_index = owner;
                castle.construction_id = row.source_id;
                castle.construction_position = row.position;
                castle.child_chain_slots[0] = child_slot;
                castle.child_chain_models[0] = row.model;
                castle.child_chain_active[0] = true;
                castle.construction_child_active = true;
                self.slots.slot_generations.entry(child_slot).or_default();
                self.castle_children.push(CastleChild {
                    source_entity_index: child_slot,
                    entity_rng: row.entity_rng,
                    id_entity_index: row.source_id,
                    source_class: row.class,
                    parent_entity_index: slot,
                    owner_entity_index: owner,
                    player_entity_index: row.source_player_entity_index(),
                    position: row.position,
                    axis_position: axis(&row),
                    model: row.model,
                    action: row.action,
                    mana: row.mana,
                    max_mana: row.max_mana,
                    life: row.life,
                    max_life: row.max_life,
                    speed: row.actual_speed,
                    target_sphere_slot: row.source_word_96(),
                    pending_damage: dword(&row, 98),
                    pending_attacker_entity_index: word(&row, 102),
                    damage_attacker_entity_index: word(&row, 42),
                    killer_entity_index: word(&row, 40),
                    source_byte_3e: row.phase,
                    source_byte_39: row.record[61],
                    source_byte_3b: row.byte_3b,
                    cave_collision_cooldown: row.record[74],
                    source_dword_10: row.source_dword_10(),
                    source_word_2e: castle_state(&row) as i16,
                    construction_target_height: row.subspell_index as i16,
                    source_subspell_index: row.subspell_index,
                    yaw: row.yaw as u16,
                    roll: row.source_roll() as u16,
                    visual_index: word(&row, 94),
                    control_flags: row.control_flags,
                    chain_previous_slot: word(&row, 54),
                    chain_next_slot: word(&row, 56),
                    source_byte_43: row.record[71],
                    source_word_4a: word(&row, 78),
                    active: true,
                });
                self.source_rng.insert(child_slot, row.entity_rng);
                entities[usize::from(child_slot)].active = false;
                entities[usize::from(child_slot)].record[2] = 0;
            }
            self.link_castle_owner(owner, slot);
            if owner == self.local_player_entity_index {
                self.player_castle_entity_index = slot;
                self.player_castle_stage = root.source_dword_10() as u8;
            }
            entities[usize::from(slot)].active = false;
            entities[usize::from(slot)].record[2] = 0;
            adopted += 1;
        }
        adopted
    }

    /// Allocate the class-3/model-2 row created by the human flyer collision
    /// callback.  This is deliberately separate from the authored/test
    /// `build_castle_at` path: the public spell route first owns a live
    /// class-9/model-10 flyer and only then creates this seed.
    pub(crate) fn allocate_castle_root_seed(
        &mut self,
        position: Position,
        anchor_position: Position,
        owner_entity_index: u16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        // Preserve the root's live `rand_0x14` separately from the reclaim
        // stack seed, matching NewEvent's source-owned RNG stream.
        let root_source_rng = self
            .source_rng
            .get(&source_entity_index)
            .copied()
            .unwrap_or_else(|| self.new_event_rng(source_entity_index));
        self.source_rng.insert(source_entity_index, root_source_rng);
        self.install_castle_root(
            source_entity_index,
            position,
            anchor_position,
            owner_entity_index,
            true,
            false,
            true,
        )
    }

    pub(crate) fn build_castle_at(
        &mut self,
        position: Position,
        anchor_position: Position,
        owner_entity_index: u16,
        source_constructor: bool,
        emit_built_event: bool,
    ) -> Option<u16> {
        if self
            .live_castles()
            .any(|castle| castle.owner_entity_index == owner_entity_index)
        {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        // Preserve the root's live `rand_0x14` separately from the reclaim
        // stack seed.  Overflow and the stage-removal sentinel both advance
        // this stream, so falling back to `slot_rng` after the first call
        // would replay the wrong source sequence.
        let root_source_rng = self
            .source_rng
            .get(&source_entity_index)
            .copied()
            .unwrap_or_else(|| self.new_event_rng(source_entity_index));
        self.source_rng.insert(source_entity_index, root_source_rng);
        self.install_castle_root(
            source_entity_index,
            position,
            anchor_position,
            owner_entity_index,
            source_constructor,
            emit_built_event,
            true,
        )
    }

    /// Set the source Castle anchor (`axis_0x9A_154x`) used by child creation
    /// and the action-4 model-39 chain scan. The root position remains the
    /// terrain-synchronised entity position.
    pub fn set_castle_anchor(&mut self, castle_slot: u16, anchor: Position) -> bool {
        let Some(castle) = self.castle_at_mut(castle_slot) else {
            return false;
        };
        castle.anchor_position = anchor;
        true
    }

    /// Re-enter the source Castle construction action for a reset root. This
    /// is the bounded `BeginOfCastleCreation_5FA70` entry; child allocation is
    /// committed only by the following `step_castle_action` call.
    pub fn start_castle_construction(&mut self, castle_slot: u16) -> bool {
        let Some(castle) = self.castle_at_mut(castle_slot) else {
            return false;
        };
        if castle.action != 4 {
            return false;
        }
        castle.action = 5;
        castle.build_state = 0;
        castle.level = 0;
        castle.construction_slot = 0;
        castle.defense_slot = 0;
        castle.timer = 0;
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
        castle.source_word_2e = 0;
        castle.source_word_30 = 0;
        castle.defender_slots = [0; 3];
        castle.defender_count = 0;
        castle.defender_total_mana = 0;
        castle.defender_total_max_mana = 0;
        castle.defender_target_spheres = [0; 3];
        castle.auxiliary_slots = [0; 34];
        castle.auxiliary_count = 0;
        castle.auxiliary_cooldown = 0;
        castle.auxiliary_positions = [Position::default(); 34];
        castle.auxiliary_yaws = [0; 34];
        castle.auxiliary_rolls = [0; 34];
        castle.auxiliary_player_entity_indices = [0; 34];
        castle.construction_child_active = false;
        castle.defense_child_active = false;
        castle.life = 0;
        castle.max_life = 0;
        castle.mana_capacity = 5_000;
        if self.player_castle_entity_index == castle_slot {
            self.player_castle_stage = 0;
            self.player_castle_aux_flags = 0;
        }
        true
    }

    /// Commit the model-42/37BC0 construction callback's `state 2` transition.
    /// The BUILD terrain completion is applied by the canonical terrain
    /// authority.  The source keeps the child allocated, disables only its
    /// drawing, and lets the following root tick consume state 2.
    pub fn complete_castle_construction(
        &mut self,
        castle_slot: u16,
        terrain: &mut SessionTerrain,
    ) -> bool {
        let Some(castle) = self.castle_at(castle_slot).copied().filter(|castle| {
            castle.action == 5 && castle.build_state == 4 && castle.construction_child_active
        }) else {
            return false;
        };
        let Some(child) = self
            .castle_children
            .iter()
            .find(|child| child.active && child.source_entity_index == castle.construction_slot)
            .copied()
        else {
            return false;
        };
        let Some(footprint) = self
            .castle_stage_footprints
            .get(&child.cave_collision_cooldown)
            .cloned()
        else {
            return false;
        };
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            castle.construction_child_active = false;
            castle.child_chain_active[0] = false;
            castle.build_state = 2;
            castle.source_word_2e = 2;
        }
        terrain
            .apply_castle_update(
                CastleTerrainUpdate::ConstructionCompleted {
                    position: child.position,
                },
                &footprint,
            )
            .expect("validated Castle BUILD footprint accepts completion");
        if let Some(child) = self
            .castle_children
            .iter_mut()
            .find(|candidate| candidate.source_entity_index == child.source_entity_index)
        {
            child.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        }
        true
    }

    /// Pure `sub_11A10` probe. Membership is the class-3 list frozen at the
    /// source prepass; pointed-to geometry is resolved at this visit. The
    /// four map strips below deliberately preserve the source asymmetry.
    pub(crate) fn castle_upgrade_site_clear(
        &self,
        castle_slot: u16,
        terrain: &SessionTerrain,
        class3_slots: &[u16],
        entities: &[EntitySnapshot],
    ) -> bool {
        let Some(castle) = self.castle_at(castle_slot) else {
            return false;
        };
        self.castle_upgrade_site_clear_for(*castle, terrain, class3_slots, entities)
    }

    pub(crate) fn castle_upgrade_site_checks(
        &self,
        castle_slot: u16,
        terrain: &SessionTerrain,
        class3_slots: &[u16],
        entities: &[EntitySnapshot],
    ) -> [bool; 2] {
        let Some(mut castle) = self.castle_at(castle_slot).copied() else {
            return [false; 2];
        };
        let first = self.castle_upgrade_site_clear_for(castle, terrain, class3_slots, entities);
        (castle.shift_pitch, castle.shift_roll) = castle_shift_axes(castle.level);
        let following = self.castle_upgrade_site_clear_for(castle, terrain, class3_slots, entities);
        [first, following]
    }

    pub(crate) fn castle_upgrade_site_clear_for(
        &self,
        castle: CastleState,
        terrain: &SessionTerrain,
        class3_slots: &[u16],
        entities: &[EntitySnapshot],
    ) -> bool {
        let (pitch, roll) = castle_shift_axes(castle.level.wrapping_add(1));
        for &slot in class3_slots {
            if slot == castle.source_entity_index {
                continue;
            }
            let geometry = if let Some(other) = self.castle_entry(slot) {
                (other.source_model == 2).then_some((
                    other.position,
                    other.shift_yaw,
                    other.shift_pitch,
                    other.shift_roll,
                    other.shift_fov,
                ))
            } else {
                entities
                    .get(usize::from(slot))
                    .filter(|row| row.model == 2)
                    .map(|row| {
                        (
                            row.position,
                            row.array_yaw(),
                            row.array_pitch(),
                            row.array_roll(),
                            row.array_fov(),
                        )
                    })
            };
            if let Some((position, yaw, other_pitch, other_roll, fov)) = geometry
                && model76_sub106c0_matches(
                    castle.position,
                    0,
                    pitch,
                    roll,
                    256,
                    position,
                    yaw,
                    other_pitch,
                    other_roll,
                    fov,
                )
            {
                return false;
            }
        }
        let old_x = castle.shift_pitch >> 8;
        let old_y = castle.shift_roll >> 8;
        let next_x = pitch >> 8;
        let next_y = roll >> 8;
        let dx = next_x.wrapping_sub(old_x);
        let dy = next_y.wrapping_sub(old_y);
        let x = (castle.position.x.wrapping_add(128) >> 8) as u8;
        let y = (castle.position.y.wrapping_add(128) >> 8) as u8;
        let start_x = x.wrapping_sub(next_x as u8);
        let start_y = y.wrapping_sub(next_y as u8);
        let strip_clear = |x: u8, y: u8, reset_x: u8, width: i16, rows: i16| {
            // Source decrement-to-zero shorts may start negative (stage7
            // probes BUILD entry8). The read-only map repeats every256 cells
            // on each axis, so repeated cycles cannot change this predicate.
            let columns = u16::from_ne_bytes(width.to_ne_bytes()).min(256);
            let rows =
                u16::from_ne_bytes(rows.to_ne_bytes()).min(if x == reset_x { 256 } else { 257 });
            let mut row_y = y;
            for row in 0..rows {
                let mut column_x = if row == 0 { x } else { reset_x };
                for _ in 0..columns {
                    let angle = terrain.planes.angles[terrain_index(column_x, row_y)] as i8;
                    if angle < 0 || terrain.map_type == MapType::Cave && angle & 8 != 0 {
                        return false;
                    }
                    column_x = column_x.wrapping_add(1);
                }
                row_y = row_y.wrapping_add(1);
            }
            true
        };
        strip_clear(start_x, start_y, start_x, next_x.wrapping_mul(2), dy)
            && strip_clear(start_x, start_y.wrapping_add((2 * next_y - dy) as u8), start_x, next_x.wrapping_mul(2), dy)
            && strip_clear(start_x, start_y.wrapping_add(dy as u8), start_x, dx, dy)
            // v11 starts at the right x for its first row only. The source
            // resets subsequent rows to v20's LEFT x, just like v8.
            && strip_clear(start_x.wrapping_add((next_x - dx) as u8), start_y.wrapping_add(dy as u8), start_x, dx, dy)
    }

    /// Every return from `sub_11A10` runs SetShiftByCastle(current stage),
    /// including its yaw/fov reset rather than the action-4 vertical envelope.
    pub(crate) fn restore_castle_site_shifts(&mut self, castle_slot: u16) {
        if let Some(castle) = self.castle_entry_mut(castle_slot) {
            (castle.shift_pitch, castle.shift_roll) = castle_shift_axes(castle.level);
            castle.shift_yaw = 0;
            castle.shift_fov = 256;
        }
    }

    /// Source 5FA70 state 0 upgrades the Castle; state 3 reconstructs the
    /// terrain for its current stage after a stage is destroyed. The caller
    /// passes the already-selected state because the preceding holder write
    /// can address this root's own word2e through an aliased spell slot.
    pub(crate) fn begin_castle_stage_with_site(
        &mut self,
        castle_slot: u16,
        terrain: &mut SessionTerrain,
        site_clear: bool,
        selected_state: u8,
    ) -> bool {
        let Some(snapshot) = self
            .castle_at(castle_slot)
            .copied()
            .filter(|castle| castle.action == 5 && matches!(selected_state, 0 | 3))
        else {
            return false;
        };
        if selected_state == 0 {
            // 5FA70: level-zero creation bypasses 11A10; upgrades
            // recheck after the paid flyer has reached this root.
            self.restore_castle_site_shifts(castle_slot);
            if snapshot.level != 0 && !site_clear {
                let castle = self
                    .castle_entry_mut(castle_slot)
                    .expect("Castle remains installed");
                castle.build_state = 2;
                castle.source_word_2e = 2;
                castle.control_flags &= !0x40;
                self.advance_castle_phase(castle_slot);
                return true;
            }
        }
        let source_construction_start = selected_state == 0
            && snapshot.level == 0
            && snapshot.source_word_2e == 0
            && snapshot.source_class == 3
            && snapshot.source_model == 2;
        let Some(child_slot) = self.allocate_slot() else {
            if !source_construction_start {
                self.advance_castle_phase(castle_slot);
            }
            return false;
        };
        let rebuilding = selected_state == 3;
        let next_level = if rebuilding {
            snapshot.level
        } else {
            snapshot.level.saturating_add(1).max(1)
        };
        let (base_life, stage_mana_capacity) = castle_stage_stats(next_level);
        let stage_coefficient =
            self.castle_stage_coefficient_for_owner(snapshot.owner_entity_index, next_level);
        let stage_life = i32::try_from((i64::from(base_life) * i64::from(stage_coefficient)) >> 8)
            .unwrap_or(if base_life >= 0 { i32::MAX } else { i32::MIN });
        let (shift_pitch, shift_roll) = castle_shift_axes(next_level);
        if !rebuilding {
            self.retire_castle_controller_chain(snapshot.source_entity_index);
        }
        let construction_child = CastleChild {
            source_entity_index: child_slot,
            entity_rng: self.new_event_rng(child_slot),
            id_entity_index: snapshot.source_id_entity_index,
            source_class: 10,
            parent_entity_index: snapshot.source_entity_index,
            owner_entity_index: snapshot.owner_entity_index,
            player_entity_index: 0,
            position: snapshot.anchor_position,
            axis_position: Position::default(),
            model: 42,
            action: 44,
            mana: 0,
            max_mana: 0,
            // Both constructors call sub_50370, whose model-42 life is zero.
            life: 0,
            max_life: 0,
            speed: CASTLE_CHILD_DEFAULT_SPEED,
            target_sphere_slot: 0,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            damage_attacker_entity_index: 0,
            killer_entity_index: 0,
            source_byte_3e: child_slot as u8,
            source_byte_39: 0,
            // `sub_60480` overrides sub50370's byte3B to zero;
            // its BUILD child uses the source -1 completion hold.
            source_byte_3b: u8::from(rebuilding),
            cave_collision_cooldown: next_level,
            source_dword_10: 0,
            source_word_2e: 0,
            construction_target_height: 0,
            source_subspell_index: 0,
            yaw: 0,
            roll: 0,
            visual_index: 0,
            // sub60480 adds byte2 bit0; 37BC0 adds the initialized bit.
            control_flags: if rebuilding { 1 } else { 0x0001_0001 },
            chain_previous_slot: 0,
            chain_next_slot: 0,
            source_byte_43: 0,
            source_word_4a: 0,
            active: true,
        };
        self.castle_children.push(construction_child);
        if rebuilding {
            // sub_5FBD0 installs only the current-stage model 42. It leaves
            // the surviving root's life, capacity, ownership and controller
            // chain alone; 37BC0 supplies the longer -25 completion hold.
            let castle = self
                .castle_entry_mut(castle_slot)
                .expect("Castle remains installed");
            castle.construction_slot = child_slot;
            castle.construction_model = 42;
            castle.construction_action = 44;
            castle.construction_control_flags = 1;
            castle.construction_parent_slot = castle.source_entity_index;
            castle.construction_owner_entity_index = castle.owner_entity_index;
            castle.construction_id = castle.source_id_entity_index;
            castle.construction_position = castle.anchor_position;
            castle.child_chain_slots[0] = child_slot;
            castle.child_chain_models[0] = 42;
            castle.child_chain_active[0] = true;
            castle.construction_child_active = true;
            castle.build_state = 4;
            castle.source_word_2e = 4;
            self.advance_castle_phase(castle_slot);
            return true;
        }
        // `sub_613D0` removes the prior `word_0x34_52` chain, then
        // allocates the source-ordered model-79 controller points
        // from x_BYTE_DB038.  NewEvent failure is deliberately
        // non-atomic: model-42 and any committed controller prefix
        // remain installed, exactly as in the source loop.
        let mut controller_slots = [0_u16; 8];
        let mut controller_count = 0_u8;
        if let Some((selected_level, source_byte_43)) = castle_controller_selection(
            next_level,
            self.castle_controller_coefficients_for_owner(snapshot.owner_entity_index),
        ) {
            let (controller_width, controller_height) =
                castle_controller_dimensions(selected_level);
            let center_x = snapshot.position.x.wrapping_add(128).to_be_bytes()[0];
            let center_y = snapshot.position.y.wrapping_add(128).to_be_bytes()[0];
            let start_x = center_x.wrapping_sub(controller_width / 2);
            let start_y = center_y.wrapping_sub(controller_height / 2);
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
                    // `sub_613D0` exposes the controller ownership
                    // only through word32/word34; NewEvent leaves
                    // parentId zero.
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
        }
        let castle = self
            .castle_entry_mut(castle_slot)
            .expect("Castle remains installed");
        castle.construction_slot = child_slot;
        castle.construction_model = 42;
        castle.construction_action = 44;
        castle.construction_control_flags = 1;
        castle.construction_parent_slot = castle.source_entity_index;
        castle.construction_owner_entity_index = castle.owner_entity_index;
        castle.construction_id = castle.source_id_entity_index;
        castle.construction_position = castle.anchor_position;
        castle.child_chain_slots[0] = child_slot;
        castle.child_chain_models[0] = 42;
        castle.child_chain_active[0] = true;
        castle.controller_chain_slots = controller_slots;
        castle.controller_chain_count = controller_count;
        castle.controller_chain_head = controller_slots[0];
        castle.controller_chain_tail = if controller_count == 0 {
            0
        } else {
            controller_slots[usize::from(controller_count - 1)]
        };
        castle.construction_child_active = true;
        castle.build_state = 4;
        castle.level = next_level;
        castle.life = stage_life;
        castle.max_life = stage_life;
        castle.mana_capacity = stage_mana_capacity;
        castle.shift_pitch = shift_pitch;
        castle.shift_roll = shift_roll;
        // `sub_60480` writes the completed Castle shift envelope at
        // the successful child allocation, before the action-5
        // construction callback begins.
        castle.shift_yaw = -8_192;
        castle.shift_fov = 0x4000;
        castle.control_flags &= !0x40;
        // `sub_60480` commits state4 after every successful child
        // allocation, including an upgrade of a nonzero starting stage.
        castle.source_word_2e = 4;
        let completed_slot = castle.source_entity_index;
        let completed_level = castle.level;
        let owner = castle.owner_entity_index;
        self.link_castle_owner(owner, completed_slot);
        if owner == self.local_player_entity_index {
            self.player_castle_entity_index = completed_slot;
            self.player_castle_stage = completed_level;
            self.player_castle_aux_flags = 0;
        }
        self.events
            .push(EconomyEvent::CastleConstructionSound {
                source_entity_index: completed_slot,
                sound_id: 10,
            });
        self.advance_castle_phase(castle_slot);
        true
    }
}
