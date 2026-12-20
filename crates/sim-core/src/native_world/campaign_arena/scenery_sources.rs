//! Scenery and smoke source construction.
use crate::native_world::*;
use crate::campaign::mc2_rules::scenery::TREE_LIFE;
use crate::world::effects::splash::{new_splash_source, step_splash_source};
use crate::world::mana::{
    MANA_SPHERE_CONSTRUCTOR_MANA, MANA_SPHERE_INITIAL_SPEED,
    MANA_SPHERE_INITIAL_VERTICAL_VELOCITY, MANA_SPHERE_NEUTRAL_RENDER_BASE,
};

impl WorldObjectState {
    /// Allocate an implemented authored class-11 switch producer using
    /// the shared `NewEvent_4A050` source arena.  `stage_tag` is the source
    /// entity id consumed by the next `sub_4A1E0` group scan.
    pub fn allocate_authored_switch_producer(
        &mut self,
        authored_index: u16,
        model: u8,
        stage_tag: u16,
        word_10: i16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredSwitchProducer> {
        if !countdown_switch::mc2::has_constructor(model)
            || (model == 31 && self.activation_settings.secret_entry_suppressed)
        {
            return None;
        }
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
        let source = countdown_switch::mc2::authored_controller(
            source_entity_index,
            entity_rng,
            authored_index,
            model,
            stage_tag,
            word_10,
            position,
        );
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_switch_producers.push(source);
        Some(source)
    }

    /// Allocate one authored class-2/model-0/action-0 tree using the exact
    /// `AddTree_4AC40` constructor sequence.  The authored position is
    /// already terrain-grounded by `sub_4A310`; only the constructor's two
    /// signed 0..63-minus-32 offsets alter x/y before the map link is made.
    pub fn allocate_authored_tree(
        &mut self,
        authored_index: u16,
        position: Position,
        particles: &[ParticleParameter],
    ) -> Option<AuthoredTreeSource> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_authored_tree(source_entity_index, authored_index, position, particles)
    }

    /// AddTree after the source arena has selected the fixed source address.
    pub(crate) fn initialize_authored_tree(
        &mut self,
        source_entity_index: u16,
        authored_index: u16,
        position: Position,
        particles: &[ParticleParameter],
    ) -> Option<AuthoredTreeSource> {
        let birth = crate::world::scenery::trees::tree_birth(
            source_entity_index, self.new_event_rng(source_entity_index), position,
        );
        let Some(particle) = particles.get(usize::from(birth.particle)) else {
            self.release_slot(source_entity_index, None);
            return None;
        };
        let position = birth.position;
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
        let source = AuthoredTreeSource {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng: birth.rng,
            authored_index,
            source_class: 2,
            model: 0,
            action: 0,
            dword_0x10: birth.state_value,
            source_byte_38: 1,
            // AddTree writes the random 2,500..7,499 life first, then
            // CopyMaxLifeToLife restores NewEvent's default max/life of 300.
            max_life: TREE_LIFE,
            life: TREE_LIFE,
            // NewEvent starts at 8 and AddEventToMap sets the map bit 4.
            // The callback's byte-2 bit is represented by the same source
            // dword and is added only when the row is dispatched.
            control_flags: 0x0000_000c,
            owner_entity_index: 0,
            pending_damage: 0,
            particle_index: birth.particle,
            // SetHalfSpeedEntity binds the selected source particle's pose.
            yaw: (particle.rotation_speed / 2) as i16,
            pitch: (particle.speed / 2) as i16,
            roll: (particle.speed / 2) as i16,
            fov: (particle.rotation_speed / 2) as i16,
            position,
            phase: source_entity_index as u8,
            last_sphere_source_entity_index: 0,
            last_sphere_word_0x2c: 0,
            last_sphere_position_z: 0,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, birth.rng);
        self.authored_trees.push(source);
        Some(source)
    }

    /// Allocate an authored class-11/model-32 objective switch through the
    /// pinned `AddSwitch32_50B80` constructor and `sub_4A310` field writes.
    pub fn allocate_authored_model32(
        &mut self,
        authored_index: u16,
        stage_tag: u16,
        objective_stage_index: u8,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel32Source> {
        if stage_tag == 0 || objective_stage_index >= 8 {
            return None;
        }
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
        let source = AuthoredModel32Source {
            source_entity_index,
            entity_id: stage_tag,
            entity_rng,
            authored_index,
            source_class: 11,
            model: 32,
            action: 32,
            stage_tag,
            objective_stage_index,
            // The model-32 branch skips SetEntityShiftRot, so NewEvent's
            // zeroed word_0x10 remains untouched by sub_4A310.
            word_10: 0,
            // NewEvent_4A050 defaults maxLife/life to 300. AddSwitch32 does
            // not alter those words; sub_4A310 copies maxLife to life.
            max_life: 300,
            life: 300,
            // AddSwitchXX clears NewEvent's byte-zero 8 and sets bit 0,
            // yielding the exact little-endian control dword 1.
            control_flags: 1,
            source_byte_3e: source_entity_index as u8,
            position,
            fired: false,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model32.push(source);
        Some(source)
    }

    /// Consume one model-32 source's objective callback. The caller owns the
    /// objective predicate and downstream group scan; this method only
    /// applies the source's one-shot drawing/fired transition.
    pub(in crate::native_world) fn complete_authored_model32(
        &mut self,
        source_slot: u16,
    ) -> Option<AuthoredModel32Source> {
        let source = self.authored_model32.iter_mut().find(|source| {
            source.active && source.source_entity_index == source_slot && !source.fired
        })?;
        source.fired = true;
        source.drawing_enabled = false;
        source.control_flags |= ENTITY_DRAW_DISABLED_BIT;
        source.active = false;
        Some(*source)
    }

    /// Allocate the authored class-10/model-59 checkpoint row from the
    /// generic `sub_4A310` path. The pinned `ArriveCheckpoint_4EB50`
    /// constructor performs two entity-local RNG draws: max-life in
    /// `800..899`, then actual speed in `0..16`; it writes action 64/model 59
    /// and preserves the direct authored position.
    pub fn allocate_authored_model59(
        &mut self,
        authored_index: u16,
        position: Position,
    ) -> Option<AuthoredModel59Source> {
        // `ArriveCheckpoint_4EB50` checks the shared NewEvent free count
        // before it consumes either constructor RNG draw.
        if self.slots.free_slots.len() < 32 {
            return None;
        }
        let source_entity_index = self.allocate_slot()?;
        let initial_rng = self.new_event_rng(source_entity_index);
        let life_rng = next_rng16(initial_rng);
        let max_life = i16::try_from(life_rng % 0x64).expect("checkpoint life fits i16") + 800;
        let speed_rng = next_rng16(life_rng);
        let actual_speed = i16::try_from(speed_rng % 0x11).expect("checkpoint speed fits i16");
        let source = AuthoredModel59Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng: speed_rng,
            authored_index,
            source_class: 10,
            model: 59,
            action: 64,
            max_life,
            life: max_life,
            actual_speed,
            // NewEvent starts with dword 8; ArriveCheckpoint applies
            // `(byte0 & 0xf6) | 1`, yielding the little-endian control dword 1.
            control_flags: 1,
            source_byte_3e: source_entity_index as u8,
            position,
            phase: source_entity_index as u8,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, speed_rng);
        self.authored_model59.push(source);
        Some(source)
    }

    fn allocate_model13_smoke_child_after_global_draw(
        &mut self,
        position: Position,
        max_life: i16,
    ) -> Option<u16> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_model13_smoke_child(source_entity_index, position, max_life)
    }

    /// Complete SetSmoke4 after its caller has obtained the canonical slot.
    /// SourceArena uses this same initializer when raw replacement rows are
    /// present; it must not return that slot to the free stack and allocate again.
    pub(crate) fn initialize_model13_smoke_child(
        &mut self,
        source_entity_index: u16,
        position: Position,
        max_life: i16,
    ) -> Option<u16> {
        let initial_rng = self.new_event_rng(source_entity_index);
        let entity_rng = next_rng16(initial_rng);
        let actual_speed =
            i16::try_from(entity_rng % 0x35 + 51).expect("model-59 smoke child speed fits");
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
        self.model59_smoke_children.push(Model59SmokeChild {
            source_entity_index,
            entity_rng,
            source_word_30: 0,
            pending_damage: 0,
            pending_attacker_entity_index: 0,
            source_class: 10,
            model: 13,
            action: 13,
            max_life,
            life: max_life,
            max_speed: 30,
            actual_speed,
            dword_0x10: 0,
            particle_index: 67,
            yaw: 0,
            control_flags: 0x0002_0000,
            position,
            phase: source_entity_index as u8,
            drawing_enabled: true,
            active: true,
        });
        Some(source_entity_index)
    }

    /// Retain a completed canonical SetSmoke4 packet in the existing typed
    /// carrier. Construction, allocation, RNG and map insertion have already
    /// happened in world::effects; this adapter copies current state only.
    pub(crate) fn adopt_checkpoint_smoke(&mut self, row: &EntitySnapshot) {
        self.model59_smoke_children.push(Model59SmokeChild {
            source_entity_index: row.index,
            entity_rng: row.entity_rng,
            source_word_30: row.source_word_30(),
            pending_damage: row.source_wind_spell_payload(),
            pending_attacker_entity_index: row.source_wind_spell_owner(),
            source_class: row.class,
            model: row.model,
            action: row.action,
            max_life: row.max_life as i16,
            life: row.life as i16,
            max_speed: i16::from_le_bytes(row.record[138..140].try_into().unwrap()),
            actual_speed: row.actual_speed,
            dword_0x10: row.source_dword_10(),
            particle_index: row.particle_parameter_index.expect("canonical smoke particle"),
            yaw: row.yaw,
            control_flags: row.control_flags,
            position: row.position,
            phase: row.phase,
            drawing_enabled: !row.drawing_disabled(),
            active: row.active,
        });
    }

    /// Construct the class-2 ballistic death smoke through the shared
    /// `SetParticleSmoke3B -> SetSmoke4` path. The global draw occurs before
    /// allocation and therefore remains observable when the arena is full.
    pub(in crate::native_world) fn allocate_ballistic_death_smoke(&mut self, position: Position) -> Option<u16> {
        self.global_rng = next_rng32(self.global_rng);
        let max_life = i16::try_from(self.global_rng % 0x17 + 17)
            .expect("ballistic death-smoke life fits i16");
        self.allocate_model13_smoke_child_after_global_draw(position, max_life)
    }

    /// Allocate the authored class-10/model-53/action-58 row from remc2
    /// `sub_504B0`.
    /// The constructor intentionally does not add the row to the render map;
    /// it writes its authored position directly, sets action 58/model 53,
    /// life 6, subspell 3000, and clears NewEvent's default control bit 0x08.
    /// The remaining NewEvent defaults are retained because `sub_38B90`
    /// consumes the source RNG immediately on its live callback path.
    pub fn allocate_authored_model53(
        &mut self,
        authored_index: u16,
        position: Position,
    ) -> Option<AuthoredModel53Source> {
        let source_entity_index = self.allocate_slot()?;
        let entity_rng = self.new_event_rng(source_entity_index);
        let source = AuthoredModel53Source {
            source_entity_index,
            entity_id: source_entity_index,
            entity_rng,
            authored_index,
            source_class: 10,
            model: 53,
            action: 58,
            max_life: 6,
            life: 6,
            subspell_index: 3000,
            actual_speed: 16,
            source_yaw: 0,
            dword_0x10: 0,
            control_flags: 0,
            shift_rot_x: 0,
            shift_rot_y: 0,
            source_byte_39: -6,
            byte_0x43: 10,
            byte_0x44: 0,
            byte_0x46: 0,
            word_0x2c: 0,
            sprite_index: 0,
            last_sound_id: 0,
            water_spawn_requested: false,
            position,
            phase: source_entity_index as u8,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model53.push(source);
        Some(source)
    }

    /// Run remc2 class-10/action-58 `sub_38B90` for one live source turn.
    ///
    /// `sub_504B0` is the only pinned constructor for this action and creates
    /// model 53. The callback decrements life before its negative terminal
    /// return, latches sound 30 and shifts, then advances the RNG before
    /// walking the current SEARCH.DAT class (0,2,4,6,1,3,5). Each accepted
    /// child is the existing `NewAdd0A00_4E320` model-0 arena row with the
    /// source's copied identity and action-58 control/shift overrides.
    pub fn step_authored_model53_slot(&mut self, source_slot: u16) -> bool {
        let Some(source_index) = self
            .authored_model53
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };

        let mut source = self.authored_model53[source_index];
        let life_before = source.life;
        source.life = source.life.wrapping_sub(1);
        if life_before >= 0 {
            if source.control_flags & 0x02 == 0 {
                source.control_flags |= 0x0001_0002;
                source.last_sound_id = 30;
            }
            let signed_term = 768_i32 * source.dword_0x10;
            source.shift_rot_x =
                i16::try_from(signed_term / 4).expect("Level 2 action-58 shift rotation fits i16");
            source.shift_rot_y = 512;

            // The scheduler applies sub_10C80 before these child allocations.
            // AddE7EE0x(n, n) selects only SEARCH class n; sub_10130's
            // terminal coordinate is not consumed by the == 1 loop.
            let search_class = source.dword_0x10 as u8;
            let mut offsets = source_search_offsets(search_class);
            if search_class != 0 {
                offsets.drain(..source_search_offsets(search_class - 1).len());
            }
            offsets.pop();
            source.entity_rng = next_rng16(source.entity_rng);
            for (offset_x, offset_y) in offsets {
                source.entity_rng = next_rng16(source.entity_rng);
                let child_x = i32::from(source.position.x) - 96
                    + 160 * i32::from(offset_x)
                    + i32::from(source.entity_rng % 0x81)
                    - 64;
                source.entity_rng = next_rng16(source.entity_rng);
                let child_y = i32::from(source.position.y) - 96
                    + 160 * i32::from(offset_y)
                    + i32::from(source.entity_rng % 0x81)
                    - 64;
                let child_position = Position {
                    x: child_x as u16,
                    y: child_y as u16,
                    z: source.position.z,
                };
                let _ = self.allocate_model0_child(
                    source_slot,
                    source.entity_id,
                    source.source_yaw,
                    child_position,
                    0x0003_0080,
                    512,
                    512,
                );
            }
            source.dword_0x10 = (source.dword_0x10 + 2).rem_euclid(7);
        }
        // ApplyEvents advances byte 0x3E even when sub_38B90 returns its
        // terminal positive result, so the typed phase follows every visit.
        source.phase = source.phase.wrapping_add(1);
        self.source_rng.insert(source_slot, source.entity_rng);
        self.authored_model53[source_index] = source;
        true
    }

    /// Materialize remc2's shared `NewAdd0A05_4E570` constructor. Authored
    /// group rows and model-53's water branch both produce class 10/model 5/
    /// action 5 with max/life 8, subspell 0, control dword 0x20000, grounded,
    /// mapped, and sprite 244.
    pub fn allocate_authored_model5_water_splash(
        &mut self,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel5WaterSplashSource> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_authored_model5_water_splash(source_entity_index, position, terrain)
    }

    pub(crate) fn initialize_authored_model5_water_splash(
        &mut self,
        source_entity_index: u16,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<AuthoredModel5WaterSplashSource> {
        let entity_rng = self.new_event_rng(source_entity_index);
        let mut grounded_position = position;
        grounded_position.z = terrain.ground_height(position);
        if self
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_entity_index,
                active: true,
                x: grounded_position.x,
                y: grounded_position.y,
            })
            .is_err()
        {
            self.release_slot(source_entity_index, None);
            return None;
        }
        let source = new_splash_source(source_entity_index, entity_rng, source_entity_index, grounded_position, None);
        self.source_rng.insert(source_entity_index, entity_rng);
        self.authored_model5_water_splashes.push(source);
        Some(source)
    }

    /// Run the bounded action-5 lifecycle from `AddAsh0A_05_318B0`: consume
    /// the eight-life splash window, emit source sound 27 once through the
    /// typed sidecar, then disable drawing and retire the row on the following
    /// callback. `sub_585A0` uses the retained particle's animation limit
    /// unless a current-address visual write supplied an explicit limit.
    /// Ordinary scheduled visits use `effects::visit` and the following
    /// owning source boundary; startup `ApplyEvents` runs its own cleanup.
    pub fn step_authored_model5_water_splash_slot(
        &mut self,
        source_slot: u16,
        particles: &[ParticleParameter],
    ) -> bool {
        let Some(source) = self
            .authored_model5_water_splashes
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let animation_limit = if source.life >= 0 {
            let Some(limit) = source.animation_limit.or_else(|| {
                particles.get(usize::from(source.sprite_index))?.animation_limit()
            }) else {
                return false;
            };
            source.animation_limit = Some(limit);
            limit
        } else {
            source.animation_limit.unwrap_or(0)
        };
        let step = step_splash_source(i32::from(source.life), source.animation_frame, animation_limit, source.control_flags);
        source.life = step.life as i16;
        source.animation_frame = step.frame;
        source.control_flags = step.flags;
        if step.sound { source.last_sound_id = 27; }
        if step.hidden { source.drawing_enabled = false; source.active = false; }
        source.phase = source.phase.wrapping_add(1);
        self.source_rng.insert(source_slot, source.entity_rng);
        true
    }

    /// Allocate the authored class-10/subtype-39 consumer from the generic
    /// `sub_4A310` path.  The pinned subtype table selects
    /// `CreateManaSphere512_50080`, whose constructor writes a model-39,
    /// action-41 sphere with a fixed 512 mana payload.  These rows are
    /// dormant authored records, so their source owner/player links remain
    /// zero until a later source-owned claim/possession callback changes
    /// them; no relation is inferred from the activating switch.
    pub fn allocate_authored_model39(
        &mut self,
        _authored_index: u16,
        trigger_source_entity_index: u16,
        position: Position,
    ) -> Option<ManaSphere> {
        let source_entity_index = self.allocate_slot()?;
        self.initialize_authored_model39(source_entity_index, trigger_source_entity_index, position)
    }

    /// CreateManaSphere after the source arena has assigned its fixed address.
    pub(crate) fn initialize_authored_model39(
        &mut self,
        source_entity_index: u16,
        trigger_source_entity_index: u16,
        position: Position,
    ) -> Option<ManaSphere> {
        self.initialize_source_mana_sphere(
            source_entity_index, trigger_source_entity_index, position,
            MANA_SPHERE_CONSTRUCTOR_MANA, 0, MANA_SPHERE_NEUTRAL_RENDER_BASE,
        )
    }

    pub(crate) fn initialize_source_mana_sphere(
        &mut self,
        source_entity_index: u16,
        trigger_source_entity_index: u16,
        position: Position,
        mana: i32,
        owner: u16,
        render_base: u16,
    ) -> Option<ManaSphere> {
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
        let mut sphere = ManaSphere::at_rest(source_entity_index, entity_rng, position, mana, owner);
        // CreateManaSphere_500C0 starts the sphere rising before the first
        // ordinary callback. A later source visit can then handle its movement.
        sphere.vertical_velocity = MANA_SPHERE_INITIAL_VERTICAL_VELOCITY;
        sphere.actual_speed = MANA_SPHERE_INITIAL_SPEED;
        sphere.apply_particle_color(render_base);
        self.source_rng.insert(source_entity_index, entity_rng);
        self.spheres.push(sphere);
        self.refresh_owner_mana_rows();
        self.events.push(EconomyEvent::ManaSphereSpawned {
            sphere_id: sphere.id,
            source_entity_index: trigger_source_entity_index,
            mana: sphere.mana,
        });
        Some(sphere)
    }

    /// Resolve one live authored action-0/action-1 switch callback. The caller
    /// supplies the source `CompareAxisWithShift` result. Group consumption,
    /// drawing disable, and the common phase epilogue remain separate because
    /// remc2 rebuilds/consumes the authored group before hiding the producer.
    pub fn step_authored_switch_producer_slot(
        &mut self,
        source_slot: u16,
        overlap: bool,
    ) -> Option<u16> {
        let source = self
            .authored_switch_producers
            .iter()
            .find(|source| source.active && source.source_entity_index == source_slot)?;
        (source.phase & 7 == 0 && overlap).then_some(source.stage_tag)
    }

    /// Disable a one-shot authored switch after its group scan has returned.
    pub fn complete_authored_switch_producer_slot(&mut self, source_slot: u16) -> bool {
        let Some(source) = self
            .authored_switch_producers
            .iter_mut()
            .find(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        source.fired = true;
        source.drawing_enabled = false;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: source.active,
                x: source.position.x,
                y: source.position.y,
            })
            .ok();
        true
    }
}
