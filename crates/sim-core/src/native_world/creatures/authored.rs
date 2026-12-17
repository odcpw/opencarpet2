//! Dispatch imported MC2 creature rows to their species-specific constructors and callbacks.
//! The campaign scheduler owns visit order and the source arena owns slot lifetime.

use super::super::*;
use super::{archer::mc2 as archer, dragon, settlements::trader};

/// Fields owned by the Goat family that arena-only target reads also need.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct GoatTargetFields {
    pub control_flags: u32,
    pub parent: u16,
    pub stage_index: u8,
    pub stage_mode: u8,
    pub stage_relation: u16,
}

impl GoatTargetFields {
    const NEW: Self = Self {
        control_flags: 8,
        parent: 0,
        stage_index: 0,
        stage_mode: 0,
        stage_relation: 0,
    };

    fn from_goat(goat: &GoatState) -> Self {
        Self {
            control_flags: goat.control_flags,
            parent: goat.parent_entity_index,
            stage_index: goat.stage_var_1 as u8,
            stage_mode: goat.stage_var_2 as u8,
            stage_relation: goat.stage_target,
        }
    }
}

/// Update the root's source proximity countdown and return the cadence inherited by its children.
pub(crate) fn step_root_proximity(
    root: &mut ImportedCreature,
    control_flags: u32,
    player: Position,
) -> Option<u8> {
    // These constructors initialize source byte3A to zero and never write it.
    let mut countdown = creatures::proximity::ProximityCountdown {
        remaining: root.source_byte_39,
        delay: 0,
    };
    let inherited = countdown.step(root.life, control_flags, root.position, player);
    root.source_byte_39 = countdown.remaining;
    inherited
}


#[cfg(test)]
mod tests;

/// Consume the one source-shaped damage mailbox visit for a Day Bee.
///
/// The pinned `sub_1F660 -> sub_1BF90` path clears only the attacker word;
/// the damage dword remains the source's last applied payload.  Returning
/// `Some(lethal)` tells the enclosing cursor to skip the ordinary action
/// body: the source branches directly to action 18 or action 20 from this
/// callback, so no target scan or extra RNG draw is permitted on the same
/// visit.
impl WorldObjectState {
    pub(in crate::native_world) fn consume_authored_bee_damage_mailbox(
        &mut self,
        source: &mut BeeCreatureRuntime,
    ) -> Option<bool> {
        let hit = creatures::bee::consume_action17_mailbox(source)?;
        self.events.push(EconomyEvent::DamageApplied {
            target_entity_index: source.entity_id,
            attacker_entity_index: hit.attacker,
            damage: hit.damage,
            lethal: hit.lethal,
        });
        Some(hit.lethal)
    }

    /// Record one `PreKillEntity_1C890` creature-credit increment.  The
    /// source owns this counter on the qualifying class-3/model-0 player
    /// carrier; the typed Level 2 package does not serialize that unrelated
    /// Type_str_164 byte, so this reset-scoped map is its lossless projection.
    pub fn record_authored_creature_kill(&mut self, killer_entity_index: u16) -> bool {
        if killer_entity_index == 0 {
            return false;
        }
        let count = self
            .authored_bee_kill_census
            .entry(killer_entity_index)
            .or_default();
        *count = count.wrapping_add(1);
        true
    }

    /// Frozen compatibility name for existing Bee-specific callers/tests.
    pub fn record_authored_bee_kill(&mut self, killer_entity_index: u16) -> bool {
        self.record_authored_creature_kill(killer_entity_index)
    }

    #[must_use]
    pub fn authored_bee_kill_census(&self, killer_entity_index: u16) -> u32 {
        self.authored_bee_kill_census
            .get(&killer_entity_index)
            .copied()
            .unwrap_or(0)
    }

    pub(crate) fn decrement_source_creature_population(&mut self) {
        if self.source_creature_population != 0 {
            self.source_creature_population -= 1;
        }
    }

    pub(crate) fn increment_source_creature_population(&mut self) {
        self.source_creature_population = self.source_creature_population.saturating_add(1);
    }

    /// Run the phase-gated `sub_1F850 -> KillEntity_1C930` tail for an
    /// action-21 Bee.  Phases 1..7 remain live and consume no allocations or
    /// RNG; the source's byte-0x3E epilogue advances after this helper and
    /// admits the exact output/reclaim branch only at phase 0 modulo 8.
    pub(in crate::native_world) fn step_authored_bee_death_tail(
        &mut self,
        source: &mut BeeCreatureRuntime,
        terrain: &SessionTerrain,
    ) {
        if !creatures::bee::death_conversion_requested(source) {
            return;
        }

        let _ = self.spawn_mana_sphere_from_death(
            source.source_entity_index,
            source.position,
            source.yaw,
            source.entity_rng,
            source.mana,
            self.source_owner(source.source_entity_index),
            terrain,
        );
        if source.control_flags & 0x0010_0000 == 0 {
            let _ = self.spawn_death_burst_from_death_with_id(
                source.source_entity_index,
                source.entity_id,
                source.position,
            );
        }
        self.deferred_bee_reclaims
            .insert(source.source_entity_index);
    }
}

impl WorldObjectState {
    /// Allocate an authored class-5 Goat, Archer, or Skeleton. Worms use
    /// their family constructor over the shared SourceArena.
    pub fn allocate_authored_class5(
        &mut self,
        authored_index: u16,
        model: u8,
        position: Position,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        self.allocate_authored_class5_with_max_life(authored_index, model, position, None, terrain)
    }

    /// Allocate a Goat from an imported authored record.
    pub fn allocate_authored_goat(
        &mut self,
        authored_index: u16,
        position: Position,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        self.allocate_placed_goat(Some(authored_index), position, max_life, terrain)
    }

    /// Allocate a Goat through the ordinary family constructor. A hosted
    /// placement has no entry in the imported authored-record table.
    pub(crate) fn allocate_placed_goat(
        &mut self,
        authored_index: Option<u16>,
        position: Position,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if max_life <= 0 {
            return None;
        }
        self.allocate_authored_class5_with_max_life(
            authored_index.unwrap_or(u16::MAX),
            crate::goat::GOAT_MODEL,
            position,
            Some(max_life),
            terrain,
        )
    }

    /// Allocate a semantic Skeleton through the ordinary model-9 constructor
    /// while preserving the package's source-width and lifecycle fields.
    pub fn allocate_authored_skeleton(
        &mut self,
        authored_index: u16,
        position: Position,
        max_life: i32,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if max_life <= 0 {
            return None;
        }
        self.allocate_authored_class5_with_max_life(
            authored_index,
            9,
            position,
            Some(max_life),
            terrain,
        )
    }

    fn allocate_authored_class5_with_max_life(
        &mut self,
        authored_index: u16,
        model: u8,
        position: Position,
        max_life_override: Option<i32>,
        terrain: &SessionTerrain,
    ) -> Option<ImportedCreature> {
        if model == dragon::DRAGON_MODEL {
            return self.allocate_authored_dragon(
                authored_index,
                position,
                max_life_override.unwrap_or(dragon::DRAGON_LIFE),
                terrain,
            );
        }
        if model == trader::TRADER_MODEL {
            return max_life_override.and_then(|max_life| {
                self.allocate_authored_trader(authored_index, position, max_life, terrain)
            });
        }
        if model == archer::ARCHER_MODEL {
            return self.allocate_authored_archer(authored_index, position, terrain);
        }
        let (
            action,
            minimum_speed,
            maximum_speed,
            actual_speed,
            max_life,
            mana,
            max_mana,
            subspell_index,
            dword_0x10,
            particle_index,
        ) = match model {
            crate::goat::GOAT_MODEL => (
                crate::goat::GOAT_CONSTRUCTOR_ACTION,
                crate::goat::GOAT_CONSTRUCTOR_MINIMUM_SPEED,
                crate::goat::GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
                crate::goat::GOAT_CONSTRUCTOR_MAXIMUM_SPEED,
                max_life_override.unwrap_or(crate::goat::GOAT_CONSTRUCTOR_LIFE),
                crate::goat::GOAT_CONSTRUCTOR_MANA,
                0,
                0,
                0,
                crate::goat::GOAT_RENDER_PARAMETER_INDEX,
            ),
            9 => (
                72,
                crate::level_definition::SKELETON_CLASS_PROPERTIES.minimum_speed,
                0,
                crate::level_definition::SKELETON_CLASS_PROPERTIES.minimum_speed,
                max_life_override
                    .unwrap_or(crate::level_definition::SKELETON_CLASS_PROPERTIES.max_life),
                crate::level_definition::SKELETON_CLASS_PROPERTIES.max_life >> 1,
                0,
                crate::level_definition::SKELETON_CLASS_PROPERTIES.initial_subspell,
                16,
                campaign_shared_families::MC2_SKELETON_ASSETS.initial_particle,
            ),
            _ => return None,
        };
        let source_entity_index = self.allocate_slot()?;
        let initial_rng = self.new_event_rng(source_entity_index);
        // `AddCreature_4B490` performs no constructor RNG draw. The other
        // constructors consume their source-local orientation draw here.
        let entity_rng = if model == crate::goat::GOAT_MODEL {
            initial_rng
        } else {
            next_rng16(initial_rng)
        };
        let source_byte_3e = match model {
            crate::goat::GOAT_MODEL => {
                let phase = self.class5_model1_constructor_phase;
                self.class5_model1_constructor_phase = phase.wrapping_add(1);
                phase
            }
            4 => {
                let phase = self.class5_model4_constructor_phase;
                self.class5_model4_constructor_phase = phase.wrapping_add(1);
                phase
            }
            9 => {
                let phase = self.class5_model9_constructor_phase;
                self.class5_model9_constructor_phase = phase.wrapping_add(1);
                phase
            }
            _ => unreachable!("validated authored class-5 model"),
        };
        // AddArchers consumes the random orientation draw, then
        // SetEntityIndexAndRot(0) overwrites it with particle row 0's final
        // pose: rotation_speed/2 = 125 and speed/2 = 66.
        let (yaw, pitch, roll, fov) = if model == 4 {
            (125, 66, 66, 125)
        } else {
            (0, 0, 0, 0)
        };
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
        let source = ImportedCreature {
            source_entity_index,
            entity_rng,
            authored_index,
            model,
            action,
            minimum_speed,
            maximum_speed,
            actual_speed,
            max_life,
            life: max_life,
            mana,
            max_mana,
            subspell_index,
            dword_0x10: if matches!(model, 1 | 4) {
                i32::from(source_entity_index % 100)
            } else {
                dword_0x10
            },
            pending_word_0x62: 0,
            word_0x26: 0,
            word_0x24: 0,
            byte_0x3b: 0,
            word_0x96_150: 0,
            byte_0x46_70: 0,
            particle_index,
            source_byte_3e,
            source_byte_39: if model == crate::goat::GOAT_MODEL {
                crate::goat::GOAT_DESCRIPTOR_CADENCE.cast_unsigned()
            } else {
                0
            },
            yaw,
            pitch,
            roll,
            fov,
            shift_rot_x: if model == crate::goat::GOAT_MODEL {
                crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT
            } else if model == 4 {
                128
            } else if model == 9 {
                128
            } else {
                0
            },
            shift_rot_y: if model == crate::goat::GOAT_MODEL {
                crate::goat::GOAT_CONSTRUCTOR_COLLISION_HALF_EXTENT
            } else if model == 4 {
                256
            } else if model == 9 {
                128
            } else {
                0
            },
            position,
            phase: 0,
            drawing_enabled: true,
            active: true,
        };
        self.source_rng.insert(source_entity_index, entity_rng);
        if model == crate::goat::GOAT_MODEL {
            self.authored_goat_targets
                .insert(source_entity_index, GoatTargetFields::NEW);
            self.source_owner.insert(source_entity_index, 0);
            self.authored_class5_runtime
                .push(ImportedCreatureRuntime {
                    source_entity_index,
                    byte_0x38: 1,
                    xtype: 3,
                    descriptor_index: crate::goat::GOAT_DESCRIPTOR_INDEX,
                    pending_damage: 0,
                    linked_head: 0,
                });
        }
        self.authored_class5.push(source);
        Some(source)
    }

    /// Copy only Goat-owned mutable fields into its generic NewEvent/map
    /// projection. The Goat family remains behavior authority; the generic
    /// class-5 row remains allocation, cursor, hash, and map identity.
    pub(crate) fn sync_authored_goat_projection(&mut self, goat: &GoatState) -> bool {
        let Some(source_index) = self.authored_class5.iter().position(|source| {
            source.active
                && source.model == crate::goat::GOAT_MODEL
                && source.source_entity_index == goat.entity_index
        }) else {
            // Reset-imported Goats have no generic NewEvent projection.
            return true;
        };

        let drawing_enabled = goat.control_flags & ENTITY_DRAW_DISABLED_BIT == 0;
        self.sync_authored_goat_target(goat);
        let source = &mut self.authored_class5[source_index];
        source.entity_rng = goat.rng;
        source.action = goat.action;
        source.minimum_speed = goat.minimum_speed;
        source.maximum_speed = goat.maximum_speed;
        source.actual_speed = goat.actual_speed;
        source.max_life = goat.max_life;
        source.life = goat.life;
        source.mana = goat.mana;
        source.pending_word_0x62 = goat.pending_attacker.cast_unsigned();
        source.word_0x26 = goat.current_attacker.cast_unsigned();
        source.word_0x24 = goat.kill_credit_entity.cast_unsigned();
        source.word_0x96_150 = goat.target_entity_index.unwrap_or(0);
        source.source_byte_3e = goat.phase;
        source.source_byte_39 = goat.proximity_countdown.cast_unsigned();
        source.yaw = goat.yaw;
        source.pitch = goat.pitch;
        source.roll = goat.roll;
        source.position = goat.position;
        source.drawing_enabled = drawing_enabled;
        // Hide is not reclaim. Keep the numeric occupant allocated until the
        // following UpdateEntities prologue, including later group producers
        // which rebuild NewEvent's free arena in this same pass.
        source.active = goat.active;
        self.source_rng.insert(goat.entity_index, goat.rng);
        if let Some(runtime) = self.authored_class5_runtime_mut(goat.entity_index) {
            runtime.pending_damage = goat.pending_damage;
        }
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: goat.entity_index,
                active: goat.active,
                x: goat.position.x,
                y: goat.position.y,
            })
            .is_ok()
    }

    pub(crate) fn sync_authored_goat_target(&mut self, goat: &GoatState) {
        if let Some(target) = self.authored_goat_targets.get_mut(&goat.entity_index) {
            *target = GoatTargetFields::from_goat(goat);
        }
    }

    pub(crate) fn restore_authored_goat_targets(&mut self, goats: &GoatFamily) {
        self.authored_goat_targets.clear();
        for goat in goats.goats().iter().filter(|goat| goat.active) {
            if self.authored_class5.iter().any(|row| {
                row.active
                    && row.model == crate::goat::GOAT_MODEL
                    && row.source_entity_index == goat.entity_index
            }) {
                self.authored_goat_targets
                    .insert(goat.entity_index, GoatTargetFields::from_goat(goat));
            }
        }
    }

    pub(in crate::native_world) fn reclaim_hidden_goat_rows_at_source_boundary(&mut self) {
        let mut hidden = self
            .authored_class5
            .iter()
            .filter(|source| source.model == crate::goat::GOAT_MODEL && !source.drawing_enabled)
            .map(|source| (source.source_entity_index, source.entity_rng))
            .collect::<Vec<_>>();
        hidden.sort_by_key(|(slot, _)| *slot);
        for (slot, rng) in hidden {
            self.authored_class5
                .retain(|source| source.source_entity_index != slot);
            self.authored_class5_runtime
                .retain(|source| source.source_entity_index != slot);
            let _ = self.map_chains.sync_entity(RenderableMapSeed {
                entity_index: slot,
                active: false,
                x: 0,
                y: 0,
            });
            self.release_slot(slot, Some(rng));
        }
    }

    /// Advance one authored class-5 root through the live source cursor.
    /// Creature action tables are intentionally separate; this preserves the
    /// constructor's live row and map relation without inventing combat AI.
    pub fn step_authored_class5_slot(
        &mut self,
        source_slot: u16,
        terrain: &SessionTerrain,
    ) -> bool {
        self.step_authored_class5_slot_with_target(source_slot, None, terrain)
    }

    /// Advance one authored class-5 root with the imported target snapshot
    /// resolved by the owning reset session. The economy state does not own
    /// the imported entity arena, so the outer session supplies this
    /// source-backed relation without coupling the economy projection to the
    /// world container.
    pub(in crate::native_world) fn step_authored_class5_slot_with_target(
        &mut self,
        source_slot: u16,
        target: Option<EntitySnapshot>,
        terrain: &SessionTerrain,
    ) -> bool {
        let Some(source_index) = self
            .authored_class5
            .iter()
            .position(|source| source.active && source.source_entity_index == source_slot)
        else {
            return false;
        };
        let mut source = self.authored_class5[source_index];
        // Model-9 rows must be promoted to the authoritative raw carrier
        // before any callback or phase tail; its source flags and population
        // effects cannot be represented by this legacy typed projection.
        if source.model == 9 {
            return false;
        }
        if source.model == 3 && matches!(source.action, 25 | 216..=220) {
            self.step_authored_class5_model3(&mut source, target, terrain);
        }
        // `ApplyEvents_498A0` advances the live class-5 cursor after every
        // callback; `sub_29710` consumes this pre-increment value for its
        // 0x03/0x1f target cadence gates.
        source.source_byte_3e = source.source_byte_3e.wrapping_add(1);
        source.phase = source.phase.wrapping_add(1);
        self.authored_class5[source_index] = source;
        self.map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: source_slot,
                active: true,
                x: source.position.x,
                y: source.position.y,
            })
            .is_ok()
    }
}

/// Authored class-5/model-3, model-4, or model-9 source rows reached by a
/// Level 2 producer.  Model 4 is the `AddArchers_4BA10` group-20 constructor;
/// model 3 and model 9 remain the model-45 group-22 creature roots.
/// group-22 callback.  The pinned constructors are live arena entities (not
/// narrative markers): model 3 is the 9,000-life creature root and model 9
/// is the 1,000-life creature root.  Their detailed action callbacks remain
/// a later creature slice, but allocation, source ordering, map linkage,
/// reset, and cursor visits are source-backed here.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportedCreature {
    pub source_entity_index: u16,
    pub entity_rng: u16,
    pub authored_index: u16,
    pub model: u8,
    pub action: u8,
    pub minimum_speed: i16,
    pub maximum_speed: i16,
    pub actual_speed: i16,
    pub max_life: i32,
    pub life: i32,
    pub mana: i32,
    pub max_mana: i32,
    pub subspell_index: u16,
    pub dword_0x10: i32,
    /// Pending `str_0x5E_94.word_0x62_98` consumed by `sub_2A6B0`.
    pub pending_word_0x62: u16,
    /// Current target `word_0x26_38` written by `sub_2A6B0`.
    pub word_0x26: u16,
    /// Fallback/child link `word_0x24_36` written on the byte-0x3B-zero
    /// branch of `sub_2A6B0`.
    pub word_0x24: u16,
    /// Source `byte_0x3B_59`, retained for authored source mailbox branches.
    pub byte_0x3b: u8,
    /// Target relation `word_0x96_150` inspected by the action-25 wrapper.
    pub word_0x96_150: u16,
    /// Source selector `byte_0x46_70` used by the action-25 wrapper.
    pub byte_0x46_70: u8,
    pub particle_index: u16,
    pub source_byte_3e: u8,
    /// AddTrader_4C0B0's fixed byte-0x39 cadence value; other authored
    /// class-5 constructors leave this field at the NewEvent zero.
    pub source_byte_39: u8,
    pub yaw: i16,
    pub pitch: i16,
    pub roll: i16,
    pub fov: i16,
    pub shift_rot_x: i16,
    pub shift_rot_y: i16,
    pub position: Position,
    pub phase: u8,
    pub drawing_enabled: bool,
    pub active: bool,
}

/// Source fields required by class-5 families that are not shared by every
/// class-5 constructor. Keeping this keyed sidecar separate avoids forcing
/// unrelated model-3/model-9 rows to manufacture Trader-only state while the
/// source slot remains the single identity joining both records.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImportedCreatureRuntime {
    pub source_entity_index: u16,
    pub byte_0x38: u8,
    pub xtype: u8,
    pub descriptor_index: u16,
    pub pending_damage: i32,
    pub linked_head: u16,
}
