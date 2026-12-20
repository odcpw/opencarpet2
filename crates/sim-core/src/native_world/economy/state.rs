//! Dynamic world records and the mana projections used by Castle and player updates.

use crate::native_world::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum EconomyEvent {
    ManaSphereSpawned {
        sphere_id: u32,
        source_entity_index: u16,
        mana: i32,
    },
    ManaSphereClaimed {
        sphere_id: u32,
        owner_entity_index: u16,
    },
    ManaSphereCollected {
        sphere_id: u32,
        carrier_id: u32,
        mana: i32,
    },
    ManaSpheresMerged {
        target_sphere_id: u32,
        source_sphere_id: u32,
        owner_entity_index: u16,
        mana: i32,
    },
    ManaCarrierSpawned {
        source_entity_index: u16,
        owner_entity_index: u16,
    },
    ManaCarrierArrived {
        carrier_id: u32,
        castle_id: u16,
        mana: i32,
    },
    /// Source `AddBallon_60AB0` class-3 transfer into the typed Castle root.
    CastleDefenderArrived {
        defender_slot: u16,
        castle_id: u16,
        mana: i32,
    },
    /// Source `AddBallon_60AB0` class-10 transfer into a defender holder.
    /// This is distinct from `CastleDefenderArrived`, whose class-3 branch
    /// deposits holder mana into the Castle root.
    CastleDefenderCollectedSphere {
        defender_slot: u16,
        sphere_id: u32,
        mana: i32,
    },
    DeathBurstSpawned {
        source_entity_index: u16,
        parent_entity_index: u16,
        id_entity_index: u16,
    },
    DeathBurstExpired {
        source_entity_index: u16,
        parent_entity_index: u16,
    },
    CastleBuilt {
        source_entity_index: u16,
        owner_entity_index: u16,
    },
    CastleDestroyed {
        source_entity_index: u16,
        killer_entity_index: u16,
    },
    CastleConstructionSound {
        source_entity_index: u16,
        sound_id: u16,
    },
    CastleDestructionSound {
        source_entity_index: u16,
        sound_id: u16,
    },
    /// Source Cave defender transition sound 22 from `sub_60D50`.
    /// The C ABI presents this through the existing Castle sound code until a
    /// versioned economy-event code is allocated.
    CastleDefenderCaveSound { defender_slot: u16, sound_id: u16 },
    FireSphereCollisionSound {
        source_entity_index: u16,
        sound_id: u16,
    },
    CastleStageDestroyed {
        source_entity_index: u16,
        previous_level: u8,
        next_level: u8,
    },
    DamageApplied {
        target_entity_index: u16,
        attacker_entity_index: u16,
        damage: i32,
        lethal: bool,
    },
    /// Source `PrepareEventSound(root_slot, -1, sound)` emitted by the
    /// reachable class-5/model-3 action callbacks.
    AuthoredClass5Model3Sound {
        source_entity_index: u16,
        sound_id: u16,
    },
    /// Source `PrepareEventSound_6E450(source, player, sound)` emitted by a
    /// MC2 economy, building, or switch callback. `source_entity_index` keeps
    /// the handler's scheduler slot distinct from the exact entity argument
    /// passed to the sound preparation helper.
    PreparedSound {
        source_entity_index: u16,
        entity_index: u16,
        player_index: i16,
        sound_id: u16,
    },
}

/// MC2 dynamic object storage, indexed by the shared source arena.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorldObjectState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) debug_damage_owner: Option<u16>,
    pub(in crate::native_world) slots: crate::slot_arena::SlotArena<u16>,

    /// Slots skipped by an explicit source replacement-cursor decrement.
    /// `sub_5E310` performs one such decrement after its marker attempt;
    /// `sub_49F90` rebuilds and clears the exclusion on the next rebuild.
    pub(in crate::native_world) replacement_cursor_exclusions: BTreeSet<u16>,

    /// Monotonic identity for remc2's rebuilt class/model list heads.
    /// `NewEvent_4A050` clears every head when it takes the replacement path;
    /// ordinary free-slot allocation leaves them intact.
    pub(in crate::native_world) replacement_list_epoch: u32,

    pub(crate) global_rng: u32,
    /// Source entity[0] is the transient `sub_605E0`/`RemoveCastleStage`
    /// sentinel. Its rand_0x14 stream is independent of the Castle root.
    pub(in crate::native_world) sentinel_rng: u16,

    pub(crate) source_rng: BTreeMap<u16, u16>,

    /// Raw common-header byte 0x3E for Level 2 carriers whose reused typed
    /// domain payload does not otherwise expose that source coordinate.
    /// NewEvent initializes it from the numeric slot and UpdateEntities
    /// advances it after the callback, including on a retained tombstone.
    pub(in crate::native_world) source_phase_sidecars: BTreeMap<u16, u8>,

    pub(in crate::native_world) source_owner: BTreeMap<u16, u16>,

    /// Historical producer of a Skeleton created by creature conversion.
    pub(crate) converted_skeleton_origins: BTreeMap<u16, u16>,

    /// Private identity for authored class-10/model-45 Houses that occupy a
    /// shared numeric slot while their typed live state resides in
    /// `HouseFamily`. The authored record remains inside the MC2 adapter.
    pub(in crate::native_world) authored_house_record_by_source: BTreeMap<u16, u16>,

    pub(in crate::native_world) owner_class: BTreeMap<u16, u8>,

    pub(crate) owner_max_mana: BTreeMap<u16, i32>,

    /// Source A4 int32 at0x150, distinct from the last60F00 capacity sum.
    pub(in crate::native_world) owner_base_max_mana: BTreeMap<u16, i32>,

    pub(in crate::native_world) owner_mana_rows: Vec<OwnerManaRow>,

    pub(in crate::native_world) owner_mana_aggregate: BTreeMap<u16, i32>,

    pub(in crate::native_world) owner_mana_global: i32,

    pub(in crate::native_world) spheres: Vec<ManaSphere>,

    pub(in crate::native_world) death_bursts: Vec<DeathBurstRow>,

    pub(in crate::native_world) player_death_markers: Vec<PlayerDeathMarkerRow>,

    pub(in crate::native_world) spell_replacements: Vec<SpellReplacement>,

    pub(in crate::native_world) spell_pickups: Vec<SpellPickupSource>,

    pub(in crate::native_world) speed_trails: Vec<SpeedTrailEffect>,

    pub(in crate::native_world) terrain_strip_close_triggers: Vec<terrain_strip::TerrainStripCloseTrigger>,

    pub(in crate::native_world) authored_model45: Vec<AuthoredModel45Source>,

    pub(in crate::native_world) authored_model1: Vec<AuthoredModel1Source>,

    pub(in crate::native_world) authored_model13: Vec<AuthoredModel13Source>,

    pub(in crate::native_world) bee_creatures: Vec<BeeCreatureRuntime>,

    pub(in crate::native_world) bee_model2_constructor_phase: u8,

    pub(in crate::native_world) morph: creatures::morph::State,

    pub(in crate::native_world) authored_bee_kill_census: BTreeMap<u16, u32>,
    /// Source `str_0x364D2.dword_0x364D2`: the campaign creature-total
    /// denominator. Ordinary kills do not lower it; only a constructor/AI
    /// row that fatally blocks before becoming a valid target decrements it.
    pub(in crate::native_world) source_creature_population: u32,
    pub(in crate::native_world) deferred_bee_reclaims: BTreeSet<u16>,

    pub(in crate::native_world) authored_switch_producers: Vec<AuthoredSwitchProducer>,

    pub(in crate::native_world) authored_trees: Vec<AuthoredTreeSource>,

    pub(in crate::native_world) authored_model32: Vec<AuthoredModel32Source>,

    pub(in crate::native_world) authored_model59: Vec<AuthoredModel59Source>,

    pub(in crate::native_world) model59_smoke_children: Vec<Model59SmokeChild>,

    pub(in crate::native_world) authored_model53: Vec<AuthoredModel53Source>,

    pub(in crate::native_world) authored_model5_water_splashes: Vec<AuthoredModel5WaterSplashSource>,

    pub(in crate::native_world) model13_spawned_children: Vec<Model13SpawnedChild>,

    pub(in crate::native_world) authored_model6: Vec<AuthoredModel6Source>,

    pub(in crate::native_world) model6_spawned_children: Vec<Model6SpawnedChild>,

    pub(in crate::native_world) authored_model17: Vec<AuthoredModel17Source>,

    pub(in crate::native_world) model17_spawned_children: Vec<Model17SpawnedChild>,

    pub(crate) fields: crate::world::fields::State,

    pub(in crate::native_world) authored_model76: Vec<AuthoredModel76Source>,

    pub(in crate::native_world) model76_children: Vec<Model76Child>,

    pub(in crate::native_world) model76_tail_spawns: Vec<Model76TailSpawn>,

    pub(in crate::native_world) authored_class14: Vec<AuthoredItemSource>,

    pub(in crate::native_world) authored_class5: Vec<ImportedCreature>,

    pub(in crate::native_world) authored_class5_runtime: Vec<ImportedCreatureRuntime>,

    /// Rebuilt from the authoritative Goat family on world load.
    #[serde(skip)]
    pub(in crate::native_world) authored_goat_targets:
        BTreeMap<u16, creatures::authored::GoatTargetFields>,

    pub(in crate::native_world) authored_fireflies: Vec<AuthoredFireflyRuntime>,

    pub(in crate::native_world) authored_dragons: Vec<AuthoredDragonRuntime>,

    pub(in crate::native_world) authored_dragon_parts: Vec<AuthoredDragonPart>,

    pub(in crate::native_world) authored_class5_model3: Vec<WormRuntime>,

    pub(in crate::native_world) authored_class5_model3_children: Vec<WormSegment>,

    pub(in crate::native_world) authored_class5_archer: Vec<ArcherRuntime>,
    pub(in crate::native_world) archer_player_feedback: BTreeMap<u16, creatures::archer::ArcherPlayerFeedback>,

    pub(in crate::native_world) authored_class5_archer_children: Vec<ArcherProjectile>,

    pub(in crate::native_world) house_residents: creatures::settlements::SettlementPopulation,

    pub(in crate::native_world) class5_model0_constructor_phase: u8,

    pub(in crate::native_world) class5_model1_constructor_phase: u8,

    pub(in crate::native_world) class5_model3_constructor_phase: u8,

    pub(in crate::native_world) class5_model9_constructor_phase: u8,

    pub(in crate::native_world) class5_model14_constructor_phase: u8,

    pub(in crate::native_world) class5_model4_constructor_phase: u8,

    pub(in crate::native_world) class5_model19_constructor_phase: u8,
    /// Source `array_0x10[15]` constructor counter for Castle auxiliaries.
    pub(in crate::native_world) castle_auxiliary_constructor_phase: u8,
    /// Source `word_0x36DFE`, written by `sub_51570` for the latest model-3
    /// event and left unchanged by model 5.
    pub(in crate::native_world) class14_model3_handle: u16,
    /// Source word_0x36DFC, retained from the latest secret portal constructor.
    pub(in crate::native_world) class14_model4_handle: u16,
    pub(in crate::native_world) activation_settings: countdown_switch::ActivationSettings,

    pub(in crate::native_world) beyond_sight_effects: Vec<BeyondSightPulseEffect>,

    pub(in crate::native_world) mana_attraction_fields: Vec<ManaAttractionField>,

    pub(in crate::native_world) possession_projectiles: Vec<PossessionProjectileRow>,

    pub(in crate::native_world) possession_guidance_source_slots: Vec<u16>,

    pub(in crate::native_world) possession_guidance_stale_records: BTreeMap<u16, Position>,

    pub(in crate::native_world) possession_effects: Vec<PossessionEffect>,
    /// Transient public Fireball products.  These are born from the live
    /// family-0 holder and therefore intentionally have no baseline twin.
    pub(in crate::native_world) fireball_projectiles: Vec<FireballProjectileRow>,

    pub(in crate::native_world) carriers: Vec<ManaCarrier>,

    pub(in crate::native_world) castle_projectiles: Vec<CastleProjectile>,

    pub(in crate::native_world) castle: Vec<CastleState>,

    /// Owner and root generations guard the source player-to-Castle link
    /// against either arena slot being reused.
    pub(in crate::native_world) castle_links: BTreeMap<u16, (u32, u16, u32)>,
    pub(in crate::native_world) local_player_entity_index: u16,

    pub(in crate::native_world) castle_children: Vec<CastleChild>,
    pub(in crate::native_world) castle_defense: castle_defense::State,
    pub(in crate::native_world) castle_defenders: Vec<creatures::creature_15::CastleDefenderState>,

    pub(in crate::native_world) castle_footprint: Option<CastleBuildFootprint>,
    /// Source `RemoveCastleStage_385C0` indexes the old Castle level through
    /// DATA_BUILD00DATTAB's `byte_0x46`, rather than always using record 1.
    /// The qualified package currently binds stage 1; additional preserved
    /// TAB records can be installed through `set_castle_stage_footprint`.
    pub(in crate::native_world) castle_stage_footprints: BTreeMap<u8, CastleBuildFootprint>,
    /// Replay-only selection of the old collector target mirror.
    pub(in crate::native_world) historical_castle_economy: bool,
    /// Replay-only selection of the former Cave collector speed ordering.
    pub(in crate::native_world) historical_collector_cave_speed: bool,

    pub(crate) map_chains: RenderableMapChains,

    pub(in crate::native_world) player_mana: i32,

    pub(in crate::native_world) player_castle_entity_index: u16,

    pub(in crate::native_world) player_castle_stage: u8,

    pub(in crate::native_world) player_castle_aux_flags: u8,

    pub(in crate::native_world) player_model: u8,

    pub(in crate::native_world) player_terrain_flags: u8,

    pub(in crate::native_world) player_spell_slot_2: u16,

    pub(in crate::native_world) player_spell_holder_action: u16,

    pub(in crate::native_world) player_spell_holder_max_action: u16,
    /// Imported `sub_60810` life coefficient per Castle stage. The owner
    /// export does not expose the nested player-state array, so fixed-profile
    /// sessions default to the source identity coefficient (256); callers
    /// preserving those bytes can bind each stage explicitly.
    pub(in crate::native_world) castle_stage_coefficients: [u16; 8],
    pub(in crate::native_world) castle_owner_stage_coefficients: BTreeMap<(u16, u32), [u16; 8]>,
    /// Imported `sub_613D0` controller coefficient from the player's
    /// `array_0x24E[9 + level]`. The owner export does not expose this
    /// nested byte array, so fixed-profile sessions bind the explicit source
    /// identity value `1` unless a caller provides the preserved byte.
    pub(in crate::native_world) castle_controller_coefficients: [u8; 8],
    pub(in crate::native_world) castle_owner_controller_coefficients: BTreeMap<(u16, u32), [u8; 8]>,
    pub(in crate::native_world) events: Vec<EconomyEvent>,
}

impl WorldObjectState {
    pub(crate) fn consume_castle_hud_hit_frame(&mut self) -> bool {
        let remaining = self.player_castle_aux_flags as i8;
        if remaining <= 0 { return false; }
        self.player_castle_aux_flags = (remaining - 1) as u8;
        true
    }
}

/// One row consumed by remc2's `sub_60F00` owner-mana rebuild.  The source
/// scans the active entity arena and applies an explicit class/model filter;
/// retaining that projection keeps the aggregate independent from the
/// Castle's local defender vector.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::native_world) struct OwnerManaRow {
    pub(in crate::native_world) source_entity_index: u16,
    pub(in crate::native_world) source_class: u8,
    pub(in crate::native_world) source_model: u8,
    pub(in crate::native_world) player_entity_index: u16,
    pub(in crate::native_world) mana: i32,
    pub(in crate::native_world) active: bool,
}

pub(in crate::native_world) fn owner_mana_row_qualifies(source_class: u8, source_model: u8) -> bool {
    (source_class == 3 && matches!(source_model, 2 | 3))
        || source_class == 5
        || (source_class == 10 && matches!(source_model, 39 | 45 | 58))
}

pub(in crate::native_world) fn owner_mana_rows_from_entities(entities: &[EntitySnapshot]) -> Vec<OwnerManaRow> {
    entities
        .iter()
        .filter(|entity| {
            entity.active && owner_mana_row_qualifies(entity.class, entity.model)
        })
        .map(|entity| OwnerManaRow {
            source_entity_index: entity.index,
            source_class: entity.class,
            source_model: entity.model,
            player_entity_index: entity.source_player_entity_index(),
            mana: entity.mana,
            active: true,
        })
        .collect()
}

/// Project the active authored class-10/model-39 rows into the economy's
/// typed sphere arena.  These rows already exist in the source entity arena
/// at reset; they are not allocations and must retain their source slot,
/// entity RNG, transform, mana, control dword, and raw player relation.
///
/// `source_owner` is the lossless `playerEntityIndex_0x94` relation map built
/// by `WorldObjectState::from_parts`.  Reusing it for both owner and player
/// relations keeps the carrier gate and `sub_5F810` selector on source-backed
/// links instead of inventing a relation from the arena slot.
pub(in crate::native_world) fn static_mana_spheres_from_entities(
    entities: &[EntitySnapshot],
    source_owner: &BTreeMap<u16, u16>,
) -> Vec<ManaSphere> {
    entities
        .iter()
        .filter_map(|entity| {
            if !entity.active || entity.class != 10 || entity.model != 39 {
                return None;
            }
            let player_entity_index = *source_owner.get(&entity.index)?;
            Some(ManaSphere {
                action: entity.action,
                ordinary_damage_payload: entity.source_wind_spell_payload(),
                ordinary_damage_owner: entity.source_wind_spell_owner(),
                id: u32::from(entity.index),
                source_entity_index: entity.index,
                entity_rng: entity.entity_rng,
                position: entity.position,
                velocity_x: 0,
                velocity_y: 0,
                vertical_velocity: 0,
                yaw: entity.yaw,
                roll: entity.source_roll(),
                actual_speed: entity.actual_speed,
                max_life: entity.max_life,
                life: entity.life,
                mana: entity.mana,
                particle_index: entity
                    .particle_parameter_index
                    .unwrap_or_else(|| u16::from_le_bytes([entity.record[94], entity.record[95]])),
                collision_yaw: entity.array_yaw(),
                collision_pitch: entity.array_pitch(),
                collision_roll: entity.array_roll(),
                collision_fov: entity.array_fov(),
                owner_entity_index: player_entity_index,
                player_entity_index,
                incoming_owner_entity_index: 0,
                incoming_possession_payload: 0,
                attraction_source_entity_index: 0,
                attraction_step: 0,
                attraction_distance_high: 0,
                assigned_carrier_id: 0,
                assigned_defender_slot: 0,
                control_flags: entity.control_flags,
                phase: entity.phase,
                active: true,
                pending_delete: false,
            })
        })
        .collect()
}

pub(in crate::native_world) fn owner_mana_projection(rows: &[OwnerManaRow]) -> (BTreeMap<u16, i32>, i32) {
    // `sub_60F00` seeds the global accumulator with one before the scan.
    let mut global = 1_i32;
    let mut aggregate = BTreeMap::new();
    for row in rows.iter().filter(|row| {
        row.active && owner_mana_row_qualifies(row.source_class, row.source_model)
    }) {
        global = global.saturating_add(row.mana);
        // Only class-10/model-45 rows feed the owner's dword_0x13C.  The
        // other accepted rows feed the source max-mana/global counters via
        // `sub_61000`, but must not be substituted into this gate.
        if row.source_class == 10 && row.source_model == 45 && row.player_entity_index != 0 {
            let entry = aggregate.entry(row.player_entity_index).or_insert(0_i32);
            *entry = (*entry).saturating_add(row.mana);
        }
    }
    (aggregate, global)
}

/// Project the source `maxMana` sink implemented by `sub_61000`.
/// `sub_60F00` restores each imported player's baseline capacity before
/// scanning the active arena; qualifying rows then add their mana to the
/// player named by `playerEntityIndex_0x94`. Rows without an owner relation
/// still contribute to the source global counter, but cannot update a
/// player's capacity.
pub(in crate::native_world) fn owner_max_mana_projection(
    baseline: &BTreeMap<u16, i32>,
    rows: &[OwnerManaRow],
) -> BTreeMap<u16, i32> {
    let mut projected = baseline.clone();
    for row in rows.iter().filter(|row| {
        row.active
            && row.player_entity_index != 0
            && owner_mana_row_qualifies(row.source_class, row.source_model)
    }) {
        let entry = projected.entry(row.player_entity_index).or_insert(0_i32);
        *entry = entry.saturating_add(row.mana);
    }
    projected
}
