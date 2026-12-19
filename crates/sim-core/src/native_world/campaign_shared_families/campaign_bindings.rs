//! Campaign bindings for campaign shared families.
use super::*;

const STONE_PARTICLE: u16 = 79;

pub(super) const MODEL9_ACTION_RAW_MOVEMENT: u8 = 79;

pub(super) const PICKUP_CLASS: u8 = 15;

// Pinned remc2 `x_BYTE_D8A2E`. `SetEntityIndexAndRot_49CD0` indexes this
// table with the package-derived particle render mode.
const PARTICLE_ANIMATION_LIMITS: [u8; 38] = [
    1, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 1, 1, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8,
    9, 10, 11, 12, 13, 14, 15, 16, 0,
];

pub(in crate::native_world) fn particle_animation_limit(render_mode: u8) -> Option<u8> {
    PARTICLE_ANIMATION_LIMITS
        .get(usize::from(render_mode))
        .copied()
}

pub(super) const CONTROL_TREE_CALLBACK_BIT: u32 = 0x0002_0000;

const CONTROL_PICKUP_OWNED_BIT: u32 = 0x0000_0001;

const CONTROL_PICKUP_BYTE3_BIT1: u32 = 0x0200_0000;

/// Construct the lossless source row produced by remc2 `AddStone_4AD70`.
///
/// `NewEvent_4A050` supplies the common row defaults. The stone constructor
/// clears the initial low-byte bit 3, binds the slot-modulo-eleven word,
/// inserts the row into the map chain, copies max life to life, and installs
/// particle 79. The numeric scheduler owns the later action-3 callback and
/// common phase epilogue.
pub(in crate::native_world) fn construct_stone_source(
    source_slot: u16,
    entity_rng: u16,
    position: Position,
    map_links: (u16, u16),
    particle_pose: ParticlePose,
) -> EntitySnapshot {
    let mut record = vec![0_u8; 176].into_boxed_slice();
    record[0..2].copy_from_slice(&source_slot.to_le_bytes());
    record[2] = 1;
    record[8..12].copy_from_slice(&300_i32.to_le_bytes());
    record[12..16].copy_from_slice(&300_i32.to_le_bytes());
    record[16..20].copy_from_slice(&CONTROL_MAP_LINKED_BIT.to_le_bytes());
    record[20..24].copy_from_slice(&i32::from(source_slot % 11).to_le_bytes());
    record[24..26].copy_from_slice(&entity_rng.to_le_bytes());
    record[26..28].copy_from_slice(&map_links.0.to_le_bytes());
    record[28..30].copy_from_slice(&map_links.1.to_le_bytes());
    record[30..32].copy_from_slice(&source_slot.to_le_bytes());
    record[46..48].copy_from_slice(&100_u16.to_le_bytes());
    record[61] = (-6_i8).to_ne_bytes()[0];
    record[66] = source_slot as u8;
    record[67] = STONE_CLASS;
    record[68] = STONE_MODEL;
    record[69] = (-1_i8).to_ne_bytes()[0];
    record[70] = (-1_i8).to_ne_bytes()[0];
    record[71] = 10;
    record[73] = STONE_ACTION;
    record[80..82].copy_from_slice(&position.x.to_le_bytes());
    record[82..84].copy_from_slice(&position.y.to_le_bytes());
    record[84..86].copy_from_slice(&position.z.to_le_bytes());
    record[86..88].copy_from_slice(&particle_pose.array_yaw.to_le_bytes());
    record[88..90].copy_from_slice(&particle_pose.array_pitch.to_le_bytes());
    record[90..92].copy_from_slice(&particle_pose.array_roll.to_le_bytes());
    record[92..94].copy_from_slice(&particle_pose.array_fov.to_le_bytes());
    record[94..96].copy_from_slice(&STONE_PARTICLE.to_le_bytes());
    record[97] = particle_pose.animation_limit;
    record[134..136].copy_from_slice(&16_i16.to_le_bytes());
    // NewEvent binds source parameter row 59 and the global special-state
    // carrier. The pointer-free export stores both as one-based relations.
    record[164..168].copy_from_slice(&60_u32.to_le_bytes());
    record[168] = 2;
    record[172..176].copy_from_slice(&1_u32.to_le_bytes());

    EntitySnapshot {
        index: source_slot,
        source_id: source_slot,
        authority: EntityAuthority::FrozenObserved,
        active: true,
        max_life: 300,
        life: 300,
        next_relation: None,
        class: STONE_CLASS,
        model: STONE_MODEL,
        control_flags: CONTROL_MAP_LINKED_BIT,
        entity_rng,
        action: STONE_ACTION,
        action_marker: 0,
        level_gate: 0,
        position,
        yaw: 0,
        pitch: 0,
        fov: 0,
        phase: source_slot as u8,
        subspell_index: 100,
        byte_3b: 0,
        byte_3c: 0,
        font_type_index: 0,
        active_value: 0,
        activation_value: 0,
        mana_regen: 0,
        actual_speed: 16,
        max_mana: 0,
        mana_cost: 0,
        mana: 0,
        particle_parameter_index: Some(STONE_PARTICLE),
        parameter_relation: Some(59),
        special_relation: EntitySpecialRelation::GlobalSpecialState,
        record,
    }
}

/// `AddDolmen_4ADF0` shares NewEvent and map defaults with the stone, then
/// selects action 6, particle 39 and the fixed 1024-unit collision extents.
pub(in crate::native_world) fn construct_dolmen_source(
    source_slot: u16,
    entity_rng: u16,
    position: Position,
    particle_pose: ParticlePose,
) -> EntitySnapshot {
    let mut row = construct_stone_source(source_slot, entity_rng, position, (0, 0), particle_pose);
    row.model = 2;
    row.action = 6;
    row.particle_parameter_index = Some(39);
    row.record[68] = 2;
    row.record[73] = 6;
    row.record[94..96].copy_from_slice(&39_i16.to_le_bytes());
    row
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) enum ScenerySpawnKind {
    /// `IfSubtypeCallCreatingManaSphere_4A190(position, 10, 6)`.
    TreeDeathSphere,
    /// `IfSubtypeCallCreatingManaSphere_4A190(position, 10, 5)`.
    WaterSplash,
}

/// Complete post-constructor writes required by a scenery callback.
///
/// `inherit_source_id_from` is a live entity slot whose source id must be
/// copied onto the allocated row. A value of `None` means the scenery row's
/// own source id is used. The allocator returns the allocated source slot;
/// `None` is the source's ordinary exhausted-arena result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) struct ScenerySpawnRequest {
    pub kind: ScenerySpawnKind,
    pub source_position: Position,
    pub inherit_source_id_from: Option<u16>,
    pub fallback_source_id: u16,
    pub word_0x2c: i16,
    pub position_z: i16,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::native_world) struct TreeAction0Outcome {
    pub damage_applied: i32,
    pub death_sphere_slot: Option<u16>,
    pub water_splash_slot: Option<u16>,
    pub rng_draws: u8,
    pub drawing_disabled: bool,
}

/// Port remc2 `AddTree02_00_64E20` against an imported class-2 tree row.
///
/// The allocation callback is intentionally invoked in source order. A failed
/// death-sphere allocation clears the damage owner mailbox but consumes no RNG
/// and leaves the negative life/action untouched. Water always hides the tree,
/// even when its splash allocation fails.
pub(in crate::native_world) fn step_tree_action0<F>(
    entity: &mut EntitySnapshot,
    ground_height: i16,
    is_water: bool,
    mut allocate: F,
) -> std::result::Result<TreeAction0Outcome, CampaignSharedFamilyError>
where
    F: FnMut(ScenerySpawnRequest) -> Option<u16>,
{
    require_selector(entity, (TREE_CLASS, TREE_MODEL, TREE_ACTION))?;
    let mut outcome = TreeAction0Outcome::default();
    entity.set_control_flags(entity.control_flags | CONTROL_TREE_CALLBACK_BIT);

    let damage_owner = entity.source_upkeep_word_62();
    if damage_owner != 0 {
        let damage = entity.source_upkeep_payload();
        outcome.damage_applied = damage;
        entity.set_life(entity.life.wrapping_sub(damage));
        if entity.life < 0 {
            let word_0x2c = ((i32::from(entity.fov) * 3) >> 2) as i16;
            let position_z = if entity.position.z <= 128 {
                0
            } else {
                entity.position.z.wrapping_sub(128)
            };
            let request = ScenerySpawnRequest {
                kind: ScenerySpawnKind::TreeDeathSphere,
                source_position: entity.position,
                inherit_source_id_from: Some(damage_owner),
                fallback_source_id: entity.source_id,
                word_0x2c,
                position_z,
            };
            if let Some(source_slot) = allocate(request) {
                outcome.death_sphere_slot = Some(source_slot);
                let rng = next_source_rng16(entity.entity_rng);
                entity.set_entity_rng(rng);
                entity.set_life(i32::from(rng % 0x3c) + 130);
                entity.set_control_flags(
                    (entity.control_flags & !0x0002_0008) | CONTROL_TREE_CALLBACK_BIT,
                );
                entity.set_source_action(1);
                outcome.rng_draws = 1;
            }
        }
        entity.clear_source_upkeep_owner();
    }

    let mut position = entity.position;
    position.z = ground_height;
    entity.set_position(position);
    if is_water {
        outcome.water_splash_slot = allocate(ScenerySpawnRequest {
            kind: ScenerySpawnKind::WaterSplash,
            source_position: position,
            inherit_source_id_from: None,
            fallback_source_id: entity.source_id,
            word_0x2c: 0,
            position_z: position.z,
        });
        entity.disable_drawing();
        outcome.drawing_disabled = true;
    }
    Ok(outcome)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) struct StoneAction3Outcome {
    pub previous_position: Position,
    pub position: Position,
    pub previous_control_flags: u32,
    pub control_flags: u32,
}

/// Port remc2 `AddStatue02_01_65040` for class-2/model-1/action-3.
///
/// Despite the constructor name, dispatch is selected by action: this callback
/// only sets source control byte 2 bit 1 and snaps Z. It performs no water
/// query, allocation, RNG draw, or draw-disable transition.
pub(in crate::native_world) fn step_stone_action3(
    entity: &mut EntitySnapshot,
    ground_height: i16,
) -> std::result::Result<StoneAction3Outcome, CampaignSharedFamilyError> {
    require_selector(entity, (STONE_CLASS, STONE_MODEL, STONE_ACTION))?;
    let previous_position = entity.position;
    let previous_control_flags = entity.control_flags;
    entity.set_control_flags(entity.control_flags | CONTROL_TREE_CALLBACK_BIT);
    let mut position = entity.position;
    position.z = ground_height;
    entity.set_position(position);
    Ok(StoneAction3Outcome {
        previous_position,
        position,
        previous_control_flags,
        control_flags: entity.control_flags,
    })
}

/// Current fields at a frozen model-list address, without reapplying the
/// eligibility rules that were used when the list was built.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) struct Model9Peer {
    pub source_slot: u16,
    pub source_id: u16,
    pub position: Position,
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(in crate::native_world) struct Model9PointStageVisit {
    pub before: EntitySnapshot,
    pub after: EntitySnapshot,
    pub stage_target: Position,
    pub stage_target_read: bool,
    pub frozen_model9_slots: Vec<u16>,
    pub visited_model9_slots: Vec<u16>,
    pub peers: Vec<Model9Peer>,
    pub outcome: Model9Action79Outcome,
}

#[cfg(test)]
std::thread_local! {
    static MODEL9_POINT_STAGE_VISITS:
        std::cell::RefCell<Option<Vec<Model9PointStageVisit>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(in crate::native_world) fn start_model9_point_stage_trace() {
    MODEL9_POINT_STAGE_VISITS.with(|trace| *trace.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
pub(in crate::native_world) fn take_model9_point_stage_trace() -> Vec<Model9PointStageVisit> {
    MODEL9_POINT_STAGE_VISITS.with(|trace| trace.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
fn record_model9_point_stage_visit(
    before: Option<EntitySnapshot>,
    after: &EntitySnapshot,
    stage_target: Option<Position>,
    frozen_model9_slots: &[u16],
    visited_model9_slots: &[u16],
    peers: &[Model9Peer],
    outcome: Model9Action79Outcome,
) {
    let Some(before) = before else { return };
    MODEL9_POINT_STAGE_VISITS.with(|trace| {
        if let Some(visits) = trace.borrow_mut().as_mut()
            && visits.len() < 64
        {
            visits.push(Model9PointStageVisit {
                before,
                after: after.clone(),
                stage_target: stage_target.unwrap_or_default(),
                stage_target_read: stage_target.is_some(),
                frozen_model9_slots: frozen_model9_slots.to_vec(),
                visited_model9_slots: visited_model9_slots.to_vec(),
                peers: peers.to_vec(),
                outcome,
            });
        }
    });
}

/// Port the ordinary StageVar-kind-1 path of remc2
/// `sub_20FC0 -> sub_1D5D0(a2 = 72) -> sub_1DDA0`.
///
/// `entities` is the immutable callback-start snapshot for the source child
/// chain. After damage-free movement and the phase gate, peer avoidance reads
/// current occupants lazily in frozen pass-start model order, stopping at the
/// first overlap. The numeric
/// scheduler still owns the phase epilogue. Damage
/// enters the real reaction/pre-kill selector before movement. The caller
/// applies the population write returned by fatal terrain blockage.
pub(in crate::native_world) fn step_model9_action79<W: FlightWorld>(
    entity: &mut EntitySnapshot,
    world: &W,
    stage_target_at: impl FnOnce() -> std::result::Result<Position, String>,
    entities: &[EntitySnapshot],
    frozen_model9_slots: &[u16],
    mut peer_at: impl FnMut(u16) -> std::result::Result<Option<Model9Peer>, String>,
    mut damage_target_at: impl FnMut(u16) -> std::result::Result<Option<Model9DamageTarget>, String>,
    descriptor_flags: Option<u8>,
    reaction_pose: ParticlePose,
) -> std::result::Result<Model9Action79Outcome, Model9Action79Error> {
    require_selector(
        entity,
        (MODEL9_CLASS, MODEL9_MODEL, MODEL9_ACTION_RAW_MOVEMENT),
    )?;
    #[cfg(test)]
    let before =
        MODEL9_POINT_STAGE_VISITS.with(|trace| trace.borrow().as_ref().map(|_| entity.clone()));

    if let Some(damage_transition) =
        consume_model9_damage(entity, world, entities, &mut damage_target_at, reaction_pose,
            Model9DamageTail::Stage79 { descriptor_flags })?
    {
        let outcome = Model9Action79Outcome {
            damage_transition: Some(damage_transition),
            ..Model9Action79Outcome::default()
        };
        #[cfg(test)]
        record_model9_point_stage_visit(
            before,
            entity,
            None,
            frozen_model9_slots,
            &[],
            &[],
            outcome,
        );
        return Ok(outcome);
    }

    let (moved, movement_attempts, population_decrement) =
        step_model9_source_movement(entity, world)?;
    let mut outcome = Model9Action79Outcome {
        population_decrement,
        moved,
        movement_attempts,
        ..Model9Action79Outcome::default()
    };
    if entity.phase & 7 != 0 {
        #[cfg(test)]
        record_model9_point_stage_visit(
            before,
            entity,
            None,
            frozen_model9_slots,
            &[],
            &[],
            outcome,
        );
        return Ok(outcome);
    }

    let stage_target = stage_target_at().map_err(|reason| Model9Action79Error::StageAxisRead {
        source_slot: entity.index,
        reason,
        completed: outcome,
    })?;
    if entity.control_flags & MODEL9_BLOCKED_BIT == 0 {
        let mut roll = i16::try_from(crate::heading_for_positions(entity.position, stage_target))
            .expect("11-bit model-9 target heading");
        entity.set_source_roll(roll);
        outcome.steered = true;
        if entity.phase & 0x3f == 0 {
            let first = next_source_rng16(entity.entity_rng);
            let second = next_source_rng16(first);
            entity.set_entity_rng(second);
            let sign = 2 * (i32::from(first % 0x9d) / 79) - 1;
            roll =
                i16::try_from((i32::from(roll) + sign * (i32::from(second & 0xff) + 85)) & 0x07ff)
                    .expect("11-bit model-9 jitter heading");
            entity.set_source_roll(roll);
            outcome.rng_draws = 2;
        }
    }

    let peer_radius = i32::from(entity.array_pitch());
    #[cfg(test)]
    let mut visited_model9_slots = Vec::new();
    #[cfg(test)]
    let mut visited_peers = Vec::new();
    for &peer_slot in frozen_model9_slots {
        #[cfg(test)]
        if before.is_some() {
            visited_model9_slots.push(peer_slot);
        }
        let Some(peer) = peer_at(peer_slot).map_err(|reason| Model9Action79Error::PeerRead {
            source_slot: entity.index,
            peer_slot,
            reason,
            completed: outcome,
        })?
        else {
            continue;
        };
        #[cfg(test)]
        if before.is_some() {
            visited_peers.push(peer);
        }
        if peer.source_id == entity.source_id {
            continue;
        }
        let delta_x = (i32::from(entity.position.x.cast_signed())
            - i32::from(peer.position.x.cast_signed()))
        .abs();
        let delta_y = (i32::from(entity.position.y.cast_signed())
            - i32::from(peer.position.y.cast_signed()))
        .abs();
        if delta_x < peer_radius && delta_y < peer_radius {
            let roll = i16::try_from(crate::heading_for_positions(peer.position, entity.position))
                .expect("11-bit model-9 peer heading");
            entity.set_source_roll(roll);
            outcome.peer_avoidance_slot = Some(peer_slot);
            break;
        }
    }
    #[cfg(test)]
    record_model9_point_stage_visit(
        before,
        entity,
        Some(stage_target),
        frozen_model9_slots,
        &visited_model9_slots,
        &visited_peers,
        outcome,
    );
    Ok(outcome)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) struct PickupPlayerCandidate {
    pub entity_index: u16,
    pub model: u8,
    pub life: i32,
    pub player_color_index: u8,
    pub overlaps: bool,
    pub holder_entity_index: u16,
    pub subspell_tier: u8,
    pub left_hand_family: i16,
    pub right_hand_family: i16,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) enum PickupHand {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::native_world) struct PickupAcquisition {
    pub source_slot: u16,
    pub player_entity_index: u16,
    pub family: u8,
    pub holder_action: u8,
    pub subspell_tier: u8,
    pub hand: PickupHand,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::native_world) struct PickupActionOutcome {
    pub acquisition: Option<PickupAcquisition>,
    pub drawing_disabled: bool,
    pub internal_owner_flag_set: bool,
}

/// Row-local portion of `sub_692A0 -> sub_68FF0`, shared by every ordinary
/// spell-pickup action (`3 * family + 1`).
///
/// The returned acquisition is the caller's instruction to update the player
/// holder/hand arrays, apply the already validated `SetSpell_6D5E0` profile,
/// and emit sound 18. Candidate order must be the rebuilt source player-list
/// order. The scheduler advances `phase` after this function returns.
pub(in crate::native_world) fn step_ordinary_pickup(
    entity: &mut EntitySnapshot,
    ground_height: i16,
    internal_level_color: u8,
    candidates: &[PickupPlayerCandidate],
) -> std::result::Result<PickupActionOutcome, CampaignSharedFamilyError> {
    let family = entity.model;
    let expected_action = family.wrapping_mul(3).wrapping_add(1);
    require_selector(entity, (PICKUP_CLASS, family, expected_action))?;
    let mut outcome = PickupActionOutcome::default();

    if entity.life != 0 {
        let previous_life = entity.life;
        entity.set_life(previous_life.wrapping_sub(1));
        if previous_life == 1 {
            entity.disable_drawing();
            outcome.drawing_disabled = true;
        }
        return Ok(outcome);
    }

    let mut position = entity.position;
    if position.z > ground_height {
        position.z = position.z.wrapping_sub(128);
    }
    if position.z <= ground_height {
        position.z = ground_height;
    }
    entity.set_position(position);
    if entity.phase & 3 != 0 {
        return Ok(outcome);
    }

    for candidate in candidates {
        if candidate.model != 0 || candidate.life < 0 {
            continue;
        }
        if candidate.player_color_index == internal_level_color
            && entity.control_flags & CONTROL_PICKUP_OWNED_BIT == 0
            && candidate.holder_entity_index != 0
        {
            entity.set_control_flags(entity.control_flags | CONTROL_PICKUP_OWNED_BIT);
            outcome.internal_owner_flag_set = true;
        }
        if !candidate.overlaps || candidate.holder_entity_index != 0 {
            continue;
        }

        entity.set_control_flags(
            (entity.control_flags | CONTROL_PICKUP_OWNED_BIT) & !CONTROL_PICKUP_BYTE3_BIT1,
        );
        entity.record[44..46].copy_from_slice(&candidate.entity_index.to_le_bytes());
        let holder_action = expected_action.wrapping_sub(1);
        entity.set_source_action(holder_action);
        entity.record[58..60].copy_from_slice(&64_u16.to_le_bytes());
        let explicit_hand = u16::from_le_bytes([entity.record[78], entity.record[79]]);
        let hand = if explicit_hand != 0 {
            entity.record[78..80].fill(0);
            if explicit_hand == 2 {
                PickupHand::Left
            } else {
                PickupHand::Right
            }
        } else if candidate.left_hand_family == -1 || candidate.right_hand_family != -1 {
            PickupHand::Left
        } else {
            PickupHand::Right
        };
        outcome.acquisition = Some(PickupAcquisition {
            source_slot: entity.index,
            player_entity_index: candidate.entity_index,
            family,
            holder_action,
            subspell_tier: candidate.subspell_tier,
            hand,
        });
        break;
    }
    Ok(outcome)
}
