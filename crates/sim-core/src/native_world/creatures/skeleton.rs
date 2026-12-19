//! Real Skeleton births requested by the source field controller.

use crate::native_world::EntitySnapshot;

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

#[cfg(feature = "mc2")]
pub(crate) mod mc2;

#[cfg(feature = "mc2")]
use crate::native_world::source_target;

#[cfg(feature = "mc2")]
use crate::{
    FlightWorld,
    campaign::source_arena::{CreatureRootOrigin, SourceArena},
    level_definition::CreatureKind,
    native_world::{ParticleParameter, SessionTerrain, campaign_shared_families},
    world::fields::skeleton_summon::Birth,
};

fn word(row: &EntitySnapshot, offset: usize) -> u16 {
    u16::from_le_bytes([row.record[offset], row.record[offset + 1]])
}

/// Borrowed link state for the common source damage prelude.
pub(crate) struct SkeletonDamageLink {
    pub life: i32,
    pub attacker: u16,
    pub next: u16,
}

pub(crate) fn consume_skeleton_damage(
    row: &mut EntitySnapshot,
    max_links: usize,
    mut read_link: impl FnMut(u16) -> Result<Option<SkeletonDamageLink>, String>,
) -> Result<u8, String> {
    let mailbox = word(row, 102);
    let mut hit = 0;
    let mut attacker = 0;
    if mailbox != 0 {
        row.set_life(row.life.wrapping_sub(i32::from_le_bytes(row.record[98..102].try_into().unwrap())));
        row.clear_source_upkeep_owner();
        attacker = mailbox;
        hit = 1;
    }
    let mut child = row.word_34();
    let mut visits = 0;
    while child != 0 {
        if visits >= max_links {
            return Err("Skeleton linked damage chain cycles".into());
        }
        let current = read_link(child)?.ok_or_else(|| format!("Skeleton child address {child} is outside the source arena"))?;
        if current.life < row.life {
            row.set_life(current.life);
            attacker = current.attacker;
            hit = 1;
            break;
        }
        child = current.next;
        visits += 1;
    }
    let killer = if row.life < 0 { attacker } else { row.word_24() };
    row.set_damage_result_words(killer, attacker);
    Ok(if row.life < 0 { 2 } else { hit })
}

/// Source action74's ordinary target, heading and firing gate. The caller
/// retains ownership of target lookup, movement, allocation and feedback.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SkeletonAttackTarget {
    pub class: u8,
    pub model: u8,
    pub life: i32,
    pub control_flags: u32,
    pub position: crate::Position,
    pub half_width: i16,
}

pub(crate) fn skeleton_attack_gate(
    row: &mut EntitySnapshot,
    target: Option<SkeletonAttackTarget>,
    scan_period: u16,
    range: u16,
) -> Result<bool, String> {
    let Some(target) = target.filter(|target| target.life >= 0 && target.control_flags & 0x400 == 0) else {
        row.set_source_action(73);
        return Ok(false);
    };
    if row.phase % 10 == 0 {
        row.set_source_roll(crate::heading_for_positions(row.position, target.position) as i16);
    }
    if scan_period == 0 {
        return Err("Skeleton source attack scan period is zero".into());
    }
    if u16::from(row.phase) % scan_period != 0 {
        return Ok(false);
    }
    let target_range = i32::from(range)
        + if target.class == 3 && target.model == 2 { i32::from(target.half_width) } else { 0 };
    if i64::from(crate::distance_3d_wrapped(row.position, target.position)) < i64::from(target_range) {
        Ok(true)
    } else {
        row.set_source_action(73);
        Ok(false)
    }
}

/// Common scalar tail after the caller binds the movement particle.
pub(crate) fn finish_skeleton_attack_exit(row: &mut EntitySnapshot) {
    row.record[69] = 3;
    row.record[70] = u8::MAX;
    row.set_source_dword_10(50);
    row.set_source_byte_46(0);
}

#[cfg(all(test, feature = "mc2"))]
mod alliance_tests {
    use super::*;

    #[test]
    fn configured_other_stage_helpers_keep_source_branches_and_default_noop() {
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            std::path::PathBuf::from,
        );
        let session = CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap())
            .unwrap()
            .simulation()
            .clone();
        let slot = session.source_arena().rebuilt_class5_model_slots()[9][0];
        let handle = session.source_arena().handle(slot).unwrap();
        let player = session.state.entity_index;
        let particles = &session.session.definition.presentation.particles;
        let parameters = &session.session.definition.presentation.entity_parameters;
        let runtime = &session.session.state.live.core.runtime;

        // These selectors/links/timers are explicit source-callback controls
        // on an actual reset constructor, not claimed ordinary producers.
        for mode in [0, 11, 15, 18, 255] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = mode;
            row.apply_model76_mailbox(player, 100);
            let before = row.clone();
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            assert_eq!(arena.handle(slot), Some(handle));
            assert_eq!(
                arena.entities[usize::from(slot)],
                before,
                "source default mode{mode} is a no-op"
            );
        }
        for mode in [6, 7, 8, 9] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = mode;
            row.set_phase(0);
            let before = row.clone();
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!(after.action, 79);
            let rng = campaign_shared_families::next_source_rng16(before.entity_rng);
            if after.control_flags & 0x40000 == 0 {
                assert_eq!(after.entity_rng, rng);
                assert_eq!(
                    after.source_roll(),
                    before.source_roll().wrapping_add((rng % 113 + 142) as i16) & 2047
                );
            }
        }
        for damage in [100_u16, 1001] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = 6;
            row.apply_model76_mailbox(player, damage);
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!(after.life, 1000 - i32::from(damage));
            if damage == 1001 {
                assert_eq!((after.action, after.word_24()), (76, player));
            } else {
                assert_eq!(
                    (after.action, after.record[77], after.source_word_96()),
                    (74, 10, player)
                );
            }
        }
        for far in [false, true] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let mut runtime = runtime.clone();
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[76] = 1;
            row.record[77] = 2;
            row.record[61] = 0;
            row.set_phase(0);
            let before = row.clone();
            let point_x = if far {
                row.position.x.wrapping_add(4096)
            } else {
                row.position.x
            };
            runtime.stage_variables[1].relation = crate::native_world::RuntimeRelation::AxisScalar(
                u32::from(point_x) | (u32::from(row.position.y) << 16),
            );
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                &runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!((after.action, after.record[77]), (79, 2));
            if after.control_flags & 0x40000 == 0 {
                let first = campaign_shared_families::next_source_rng16(before.entity_rng);
                let expected = if far {
                    campaign_shared_families::next_source_rng16(first)
                } else {
                    first
                };
                assert_eq!(
                    after.entity_rng, expected,
                    "guard far={far} source draw cadence"
                );
            }
        }
        // A configured guard observation uses a real class3 carrier and the
        // source frozen list. It does not claim an authored Skeleton mode2.
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let target = source_target::read(&arena, Default::default(), player)
            .unwrap()
            .unwrap();
        assert_eq!(target.control_flags & 0x20, 0);
        let mut guard_runtime = runtime.clone();
        let mut position = target.position;
        position.x = position.x.wrapping_sub(256);
        position.z = terrain.ground_height(position);
        let row = &mut arena.entities[usize::from(slot)];
        row.set_source_action(79);
        row.record[76] = 1;
        row.record[77] = 2;
        row.record[61] = 1;
        row.set_phase(0);
        row.set_position(position);
        let heading = crate::heading_for_positions(position, target.position) as i16;
        row.set_yaw(heading);
        row.set_source_roll(heading);
        guard_runtime.stage_variables[1].relation =
            crate::native_world::RuntimeRelation::AxisScalar(
                u32::from(position.x) | (u32::from(position.y) << 16),
            );
        crate::world::effects::sync_position(&mut arena, &mut terrain, slot, position, true, false)
            .unwrap();
        let frozen = arena.rebuilt_class5_model_slots()[9].clone();
        step_other_stage_source_slot(
            &mut arena,
            &guard_runtime,
            &mut terrain,
            particles,
            parameters,
            slot,
            &frozen,
            &[player],
            Default::default(),
        )
        .unwrap();
        let after = &arena.entities[usize::from(slot)];
        assert_eq!(
            (after.action, after.record[77], after.source_word_96()),
            (74, 10, player)
        );
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let row = &mut arena.entities[usize::from(slot)];
        row.set_source_action(79);
        row.record[77] = 10;
        row.set_source_word_96(player);
        let frozen = arena.rebuilt_class5_model_slots()[9].clone();
        step_other_stage_source_slot(
            &mut arena,
            runtime,
            &mut terrain,
            particles,
            parameters,
            slot,
            &frozen,
            &[],
            Default::default(),
        )
        .unwrap();
        let after = &arena.entities[usize::from(slot)];
        assert_eq!(after.action, 74);
        assert_eq!(
            after.particle_parameter_index,
            Some(campaign_shared_families::MC2_SKELETON_ASSETS.reaction_particle)
        );
        for mode in [13, 16] {
            for target in [0, player] {
                let mut arena = session.source_arena().clone();
                let mut terrain = session.canonical_terrain().clone();
                let row = &mut arena.entities[usize::from(slot)];
                row.set_source_action(79);
                row.record[77] = mode;
                row.set_phase(1);
                put(row, 44, player);
                put(row, 50, 20);
                row.set_source_word_96(target);
                let frozen = arena.rebuilt_class5_model_slots()[9].clone();
                step_other_stage_source_slot(
                    &mut arena,
                    runtime,
                    &mut terrain,
                    particles,
                    parameters,
                    slot,
                    &frozen,
                    &[],
                    Default::default(),
                )
                .unwrap();
                let after = &arena.entities[usize::from(slot)];
                let expected =
                    20 - if mode == 13 { 1 } else { 0 } - if target == 0 { 4 } else { 0 };
                assert_eq!(word(after, 50), expected);
                assert_eq!(after.source_word_96(), target);
                assert!(!after.drawing_disabled());
            }
        }
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let attacker = arena.rebuilt_class5_model_slots()[4][0];
        let row = &mut arena.entities[usize::from(slot)];
        row.set_source_action(79);
        row.record[77] = 13;
        row.set_phase(1);
        put(row, 44, player);
        put(row, 50, 20);
        row.set_source_word_96(player);
        row.apply_model76_mailbox(attacker, 100);
        let frozen = arena.rebuilt_class5_model_slots()[9].clone();
        let result = step_other_stage_source_slot(
            &mut arena,
            runtime,
            &mut terrain,
            particles,
            parameters,
            slot,
            &frozen,
            &[],
            Default::default(),
        )
        .unwrap();
        let after = &arena.entities[usize::from(slot)];
        assert_eq!(result.feedback, [(player, 19)]);
        assert_eq!(
            (
                after.life,
                after.action,
                after.source_word_96(),
                word(after, 50)
            ),
            (900, 74, attacker, 19)
        );
        // Configured linked-child attacker0: source 1E700 compares the
        // current address-zero sentinel, even if its class/model is unusual.
        for sentinel_model in [0, 9] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let child = arena.rebuilt_class5_model_slots()[9][1];
            arena.entities[0].class = 5;
            arena.entities[0].model = sentinel_model;
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = 13;
            row.set_phase(1);
            put(row, 44, player);
            put(row, 50, 20);
            put(row, 56, child);
            row.set_source_word_96(player);
            let child_row = &mut arena.entities[usize::from(child)];
            child_row.set_life(999);
            child_row.set_damage_result_words(0, 0);
            put(child_row, 56, 0);
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            let result = step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!((after.life, after.word_26()), (999, 0));
            if sentinel_model == 9 {
                assert_eq!((after.action, after.source_word_96()), (79, player));
                assert!(result.feedback.is_empty());
            } else {
                assert_eq!((after.action, after.source_word_96()), (74, 0));
                assert_eq!(result.feedback, [(player, 19)]);
            }
        }
        for parent in [0, player] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let pose = if parent == 0 {
                let sentinel = &arena.entities[0];
                (sentinel.position, sentinel.yaw, sentinel.source_roll())
            } else {
                let current = source_target::read(&arena, Default::default(), parent)
                    .unwrap()
                    .unwrap();
                (
                    current.position,
                    current.yaw.unwrap(),
                    current.roll.unwrap(),
                )
            };
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = 12;
            put(row, 44, parent);
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            let mut expected = pose.0;
            expected.z = expected.z.max(0);
            assert_eq!(
                (after.position, after.yaw, after.source_roll()),
                (expected, pose.1, pose.2)
            );
            assert_eq!(after.drawing_disabled(), parent == 0);
        }
        // Mode17 is a launched-body source callback, configured here without
        // claiming an ordinary producer for a Skeleton with this selector.
        for target in [0, player] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let row = &mut arena.entities[usize::from(slot)];
            row.set_source_action(79);
            row.record[77] = 17;
            row.set_actual_speed(24);
            row.set_source_word_96(target);
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_other_stage_source_slot(
                &mut arena,
                runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                &[],
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!(
                (after.actual_speed, after.record[77]),
                (if target == 0 { 24 } else { 16 }, 16)
            );
            assert_eq!(arena.handle(slot), Some(handle));
        }
    }

    #[test]
    fn configured_linked_action75_keeps_source_short_circuit_follow_and_damage_order() {
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            std::path::PathBuf::from,
        );
        let session = CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap())
            .unwrap()
            .simulation()
            .clone();
        let roots = &session.source_arena().rebuilt_class5_model_slots()[9];
        let (slot, parent) = (roots[0], roots[1]);
        let (actor_handle, parent_handle) = (
            session.source_arena().handle(slot).unwrap(),
            session.source_arena().handle(parent).unwrap(),
        );
        let player = session.state.entity_index;
        let particles = &session.session.definition.presentation.particles;
        let parameters = &session.session.definition.presentation.entity_parameters;

        // Explicit configured callback states on real reset constructors;
        // they do not claim a natural producer of the linked action.
        for (link, parent_alive, damage) in [
            (false, true, 100_u16),
            (true, false, 0),
            (true, true, 0),
            (true, true, 100),
            (true, true, 1001),
        ] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let actor = &mut arena.entities[usize::from(slot)];
            actor.set_source_action(75);
            actor.set_phase(0);
            put(actor, 54, if link { parent } else { 0 });
            if damage != 0 {
                actor.apply_model76_mailbox(player, damage);
            }
            let old_life = actor.life;
            let old_position = actor.position;
            let peer = &mut arena.entities[usize::from(parent)];
            peer.set_source_action(74);
            peer.set_source_word_96(player);
            if !parent_alive {
                peer.set_life(-1);
            }
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_linked_source_slot(
                &mut arena,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                Default::default(),
            )
            .unwrap();
            assert_eq!(arena.handle(slot), Some(actor_handle));
            assert_eq!(arena.handle(parent), Some(parent_handle));
            let actor = &arena.entities[usize::from(slot)];
            if !link {
                assert_eq!(
                    (actor.action, actor.life, actor.position),
                    (73, old_life, old_position)
                );
                assert_eq!(actor.source_upkeep_word_62(), player);
            } else if !parent_alive {
                assert_eq!((actor.action, actor.word_32()), (73, 0));
                assert_eq!(actor.life, old_life);
            } else if damage == 0 {
                assert_eq!(
                    (actor.action, actor.word_32(), actor.source_word_96()),
                    (74, 0, player)
                );
                assert_eq!(
                    actor.particle_parameter_index,
                    Some(campaign_shared_families::MC2_SKELETON_ASSETS.reaction_particle)
                );
            } else {
                assert_eq!(actor.life, old_life - i32::from(damage));
                assert_eq!(actor.source_upkeep_word_62(), 0);
                assert_eq!(actor.word_32(), 0);
                let peer = &arena.entities[usize::from(parent)];
                assert_eq!(
                    (peer.action, peer.word_32(), peer.source_word_96()),
                    (74, 0, player)
                );
                if damage == 1001 {
                    assert_eq!((actor.action, actor.word_24()), (76, player));
                } else {
                    assert_eq!(
                        (actor.action, actor.word_26(), actor.source_word_96()),
                        (74, player, player)
                    );
                }
            }
        }

        // The source checks the parent's current action only on its scan
        // cadence; a linked parent can itself redirect to another peer.
        let third = roots[2];
        for (phase, parent_action) in [(1, 74), (0, 73), (0, 75)] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let actor = &mut arena.entities[usize::from(slot)];
            actor.set_source_action(75);
            actor.set_phase(phase);
            put(actor, 54, parent);
            let prior_roll = actor.source_roll();
            let peer = &mut arena.entities[usize::from(parent)];
            peer.set_source_action(parent_action);
            peer.set_source_word_96(player);
            put(peer, 54, third);
            let expected_speed = peer
                .actual_speed
                .wrapping_add(i16::from_le_bytes([peer.record[138], peer.record[139]]));
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_linked_source_slot(
                &mut arena,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                Default::default(),
            )
            .unwrap();
            let actor = &arena.entities[usize::from(slot)];
            assert_eq!(actor.action, 75);
            if phase == 1 {
                assert_eq!((actor.word_32(), actor.source_roll()), (parent, prior_roll));
            } else {
                assert_eq!(
                    actor.word_32(),
                    if parent_action == 75 { third } else { parent }
                );
                assert_eq!(actor.actual_speed, expected_speed);
            }
        }

        // If the peer address aliases the actor, the parent-side writes and
        // actor-side writes address the same current source row.
        for damage in [100_u16, 1001] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let actor = &mut arena.entities[usize::from(slot)];
            actor.set_source_action(75);
            put(actor, 54, slot);
            actor.apply_model76_mailbox(player, damage);
            let frozen = arena.rebuilt_class5_model_slots()[9].clone();
            step_linked_source_slot(
                &mut arena,
                &mut terrain,
                particles,
                parameters,
                slot,
                &frozen,
                Default::default(),
            )
            .unwrap();
            let actor = &arena.entities[usize::from(slot)];
            assert_eq!(
                (
                    actor.life,
                    actor.action,
                    actor.word_32(),
                    actor.source_word_96()
                ),
                (
                    1000 - i32::from(damage),
                    if damage == 1001 { 76 } else { 74 },
                    0,
                    player
                )
            );
            if damage == 1001 {
                assert_eq!(actor.word_24(), player);
            }
        }
    }

    #[test]
    fn configured_linked_action75_dispatches_lethal_damage_and_natural_reclaim() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::native_world::{EconomyEvent, Mc2DispatchEvent};

        let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            std::path::PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap())
            .unwrap()
            .simulation()
            .clone();
        let roots = session.source_arena().rebuilt_class5_model_slots()[9].clone();
        assert_eq!(roots.len(), 39);
        let (slot, parent) = (roots[0], *roots.last().unwrap());
        let actor = session.source_arena().handle(slot).unwrap();
        let peer = session.source_arena().handle(parent).unwrap();
        let player = session.state.entity_index;
        let credit_before = session.world_objects().authored_bee_kill_census(player);

        // Configured source-callback boundary on two actual reset Skeletons:
        // no natural action75 producer or public damage attribution is claimed.
        let arena = &mut session.session.state.live.arena;
        let row = &mut arena.entities[usize::from(slot)];
        assert_eq!((row.action, row.life, row.mana), (72, 1000, 500));
        row.record[76] = 0;
        row.record[77] = 0;
        row.set_source_action(75);
        row.set_phase(0);
        put(row, 54, parent);
        row.apply_model76_mailbox(player, 1001);
        let row = &mut arena.entities[usize::from(parent)];
        row.record[76] = 0;
        row.record[77] = 0;
        row.set_source_action(73);
        put(row, 54, slot);

        session.start_model9_callback_trace(actor);
        session.step_outer_turn(PlayerCommand::default(), 0);
        let visits = session.take_model9_callback_trace();
        assert!(
            session
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
        );
        let visit = visits
            .iter()
            .find(|visit| visit.entry.action == 75)
            .expect("actual scheduled action75 callback");
        assert_eq!(visit.source, actor);
        assert_eq!(visit.exit_handle, Some(actor));
        assert_eq!(
            (visit.entry.life, visit.entry.mailbox),
            (1000, (1001, player))
        );
        assert_eq!(
            (
                visit.exit.action,
                visit.exit.life,
                visit.exit.mailbox.1,
                visit.exit.killer
            ),
            (76, -1, 0, player)
        );
        assert_eq!(session.source_arena().handle(slot), Some(actor));
        assert_eq!(session.source_arena().handle(parent), Some(peer));
        assert_eq!(session.entities()[usize::from(slot)].word_32(), 0);
        assert_eq!(session.entities()[usize::from(slot)].phase, 1);

        let mut hidden = false;
        let mut reclaimed = false;
        let mut burst = false;
        for turn in 0..64 {
            let event_start = session.world_objects().events().len();
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "death turn {turn}"
            );
            for event in &session.world_objects().events()[event_start..] {
                burst |= matches!(event, EconomyEvent::DeathBurstSpawned { parent_entity_index, .. } if *parent_entity_index == slot);
            }
            if session.source_arena().handle(slot) == Some(actor) {
                let row = &session.entities()[usize::from(slot)];
                assert_eq!(row.word_24(), player);
                if row.drawing_disabled() {
                    hidden = true;
                    assert!(
                        !session
                            .campaign_entity_presentations(0)
                            .unwrap()
                            .iter()
                            .any(|view| view.entity_index == slot)
                    );
                }
            } else if hidden {
                reclaimed = true;
                break;
            } else {
                panic!("original linked Skeleton replaced before natural hide");
            }
        }
        assert!(
            hidden && reclaimed && burst,
            "configured action75 must reach source death and following reclaim"
        );
        assert!(!session.source_arena().rebuilt_class5_model_slots()[9].contains(&slot));
        assert_eq!(
            session.world_objects().authored_bee_kill_census(player),
            credit_before
        );
    }

    #[test]
    fn level_sixteen_objective_switch_rearms_mode4_follow_of_creature24() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::native_world::{Mc2DispatchEvent, RuntimeRelation};

        let package = std::env::var_os("MC_LEVEL16_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/skeleton-20261106-integration/current-owner-package/level16"),
            std::path::PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(16).unwrap())
            .expect("whole current Level16 owner package")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        let player_handle = session.source_arena().handle(player).unwrap();
        let switch_handle = session
            .source_arena()
            .handle(92)
            .expect("reset switch92 handle");
        assert_eq!(switch_handle.generation, 0);
        let Some(crate::campaign::source_arena::SourceEntityView::Imported(objective)) =
            session.source_arena().resolve(switch_handle)
        else {
            panic!("reset model32 switch92 must use the imported source carrier");
        };
        assert_eq!(
            (
                objective.index,
                objective.class,
                objective.model,
                objective.action,
                objective.source_id,
                objective.level_gate,
            ),
            (92, 11, 32, 32, 23, 3)
        );
        assert!(objective.active && !objective.drawing_disabled());
        let authored_switch = session
            .session
            .state
            .live
            .mission
            .authored_features()
            .iter()
            .find(|row| row.index == 393)
            .expect("actual reset objective switch record393");
        assert_eq!(
            (
                authored_switch.kind,
                authored_switch.subtype,
                authored_switch.stage_tag,
                authored_switch.parameter_1
            ),
            (11, 32, 23, 3)
        );
        assert_eq!(
            (objective.position.x, objective.position.y),
            (
                authored_switch.world_position(0).x,
                authored_switch.world_position(0).y
            )
        );
        assert_eq!(session.runtime().stage_index, 5);
        assert_eq!(session.runtime().objectives[0].stage_selectors[3], 1);
        assert_eq!(
            (
                session.runtime().stage_variables[3].kind,
                session.runtime().stage_variables[3].flags as u8,
                session.runtime().stage_variables[3].relation
            ),
            (4, 7, RuntimeRelation::AxisScalar(24))
        );
        assert!(session.source_arena().rebuilt_class5_model_slots()[24].is_empty());

        // The reset objective is incomplete: the ordinary switch visit must
        // not publish its group. Then declare objective3 complete as the
        // focused progression prerequisite; no creature or group is staged.
        session.step_outer_turn(PlayerCommand::default(), 0);
        assert!(
            session
                .cf10_production_schedule_receipts()
                .iter()
                .any(|receipt| matches!(
                    receipt,
                    crate::campaign::schedule::ScheduleReceipt::CallbackCompleted { slot: 92, .. }
                )),
            "the real reset switch visits the incomplete objective"
        );
        assert!(!session.dispatch_events().iter().any(|event| matches!(
            event,
            Mc2DispatchEvent::AuthoredGroupActivated { group: 23, .. }
        )));
        assert_eq!(session.source_arena().handle(92), Some(switch_handle));
        session
            .set_selected_objective_stage_state(2)
            .unwrap();
        let mut published23 = false;
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "group23: {:?}",
                session.dispatch_events()
            );
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 92, group: 23, authored_indices, .. }
                    if authored_indices.contains(&361) && authored_indices.contains(&406)))
            {
                published23 = true;
                break;
            }
        }
        assert!(published23, "real objective switch92 must publish group23");
        assert!(!session.source_arena().rebuilt_class5_model_slots()[24].is_empty());
        assert_eq!(
            session.runtime().stage_variables[3].flags as u8 & 4,
            0,
            "source group-end sub12870 rearms the latched model relation"
        );
        let trigger = session
            .world_objects()
            .authored_switch_producers()
            .iter()
            .find(|row| row.active && row.authored_index == 361)
            .copied()
            .expect("actual group23 area switch361");
        assert_eq!(
            (trigger.source_class, trigger.model, trigger.stage_tag),
            (11, 0, 27)
        );
        let trigger_handle = session
            .source_arena()
            .handle(trigger.source_entity_index)
            .unwrap();
        session
            .set_entity_position(player, trigger.position)
            .unwrap();
        assert_eq!(session.source_arena().handle(player), Some(player_handle));
        ACTOR_STAGE_VISITS.with(|visits| visits.borrow_mut().clear());
        let mut selected = None;
        let mut followed = false;
        let mut moved = false;
        let mut selected_source = false;
        let mut cache_retained = false;
        let mut evidence = Vec::new();
        for turn in 0..160 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "group27/follow turn {turn}: {:?}",
                session.dispatch_events()
            );
            if selected.is_none() && session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 27, authored_indices, .. }
                    if *source_slot == trigger_handle.source_slot && authored_indices.contains(&399)))
            {
                selected = session.creature_runtime_census().roots_of_kind(CreatureKind::Skeleton)
                    .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 399 }))
                    .map(|row| row.handle);
            }
            let visits =
                ACTOR_STAGE_VISITS.with(|visits| std::mem::take(&mut *visits.borrow_mut()));
            let Some(root) = selected else { continue };
            for visit in visits.into_iter().filter(|visit| visit.source == root) {
                assert_eq!(session.source_arena().handle(root.source_slot), Some(root));
                assert_eq!((visit.before.record[76], visit.before.record[77]), (3, 4));
                assert_eq!(session.runtime().stage_variables[3].flags as u8 & 4, 0);
                if let Some((target_handle, target)) = visit.target {
                    assert_eq!((target.class, target.model), (5, 24));
                    assert_eq!(
                        session.source_arena().handle(target_handle.source_slot),
                        Some(target_handle)
                    );
                    let identity = session
                        .creature_identity_for_source_slot(target_handle.source_slot)
                        .expect("actual current Creature24 root");
                    assert_eq!(
                        (identity.handle, identity.kind),
                        (target_handle, CreatureKind::Creature24)
                    );
                    assert!(
                        matches!(identity.origin, CreatureRootOrigin::AuthoredRecord { authored_record:
                        91 | 93 | 95 | 98 | 100 | 102 | 105 | 402..=410 | 468..=470 })
                    );
                    assert_eq!(word(&visit.after, 78), target_handle.source_slot);
                    if let Some(heading) = visit.follow_heading {
                        assert_eq!(
                            heading,
                            crate::heading_for_positions(visit.after.position, target.position)
                                as i16
                        );
                        followed = true;
                    }
                    moved |= (visit.before.position.x, visit.before.position.y)
                        != (visit.after.position.x, visit.after.position.y);
                    cache_retained |= word(&visit.before, 78) != 0
                        && word(&visit.before, 78) == word(&visit.after, 78);
                    if let Some(selection) = &visit.selection {
                        let inherited = selection.peers.iter().find_map(|(_, stage, relation)| {
                            (*stage == Some(selection.stage_index))
                                .then_some(*relation)
                                .flatten()
                                .filter(|slot| *slot != 0)
                        });
                        let nearest = selection
                            .candidates
                            .iter()
                            .min_by_key(|(_, position)| {
                                let dx =
                                    i64::from(position.x.wrapping_sub(selection.position.x) as i16);
                                let dy =
                                    i64::from(position.y.wrapping_sub(selection.position.y) as i16);
                                dx * dx + dy * dy
                            })
                            .map(|(slot, _)| *slot);
                        assert_eq!(
                            inherited.or(nearest),
                            Some(target_handle.source_slot),
                            "source 1E3E0 keeps the first same-stage peer cache, otherwise nearest wrapped XY target"
                        );
                        selected_source = true;
                    }
                    evidence.push((
                        turn,
                        root,
                        target_handle,
                        visit.before.position,
                        visit.after.position,
                        visit.follow_heading,
                    ));
                }
            }
            if followed && moved && selected_source && cache_retained {
                break;
            }
        }
        let root = selected.expect("actual area switch361 publishes Skeleton399 in group27");
        assert!(
            followed && moved && selected_source && cache_retained,
            "ordinary model4 follow must select/retain a current model24 target and move: {evidence:?}"
        );
        assert!(session.world_objects().map_chains().is_linked(root.source_slot));
        let row = &session.entities()[usize::from(root.source_slot)];
        let sprite = session
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|view| view.entity_index == root.source_slot)
            .expect("real Skeleton presentation");
        assert_eq!(
            (
                sprite.position,
                sprite.source_id,
                sprite.render_parameter_index
            ),
            (
                row.position,
                row.source_id,
                campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle
            )
        );
    }

    #[test]
    fn ordinary_level_three_skeleton_emergence_follows_authored_point() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::native_world::{Mc2DispatchEvent, RuntimeRelation};

        let package = std::env::var_os("MC_LEVEL3_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/settlement-20261105-integration/owner-closed-v6/level3"),
            std::path::PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(3).unwrap())
            .expect("whole current Level3 owner package")
            .simulation()
            .clone();
        let reset_hash = session.state_hash();
        let roots = session.source_arena().rebuilt_class5_model_slots()[9]
            .iter()
            .map(|&slot| session.source_arena().handle(slot).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(roots.len(), 11);
        assert!(roots.iter().all(|root| {
            let row = &session.entities()[usize::from(root.source_slot)];
            row.action == 72 && word(row, 78) == 2
        }));
        assert_eq!(
            (
                session.runtime().stage_variables[2].kind,
                session.runtime().stage_variables[2].flags as u8,
                session.runtime().stage_variables[2].relation,
            ),
            (
                1,
                1,
                RuntimeRelation::AxisScalar(108 * 256 | (194 * 256) << 16)
            )
        );

        let mut moved = None;
        for turn in 0..80 {
            let current_roots = roots
                .iter()
                .copied()
                .filter(|root| session.source_arena().handle(root.source_slot) == Some(*root))
                .collect::<Vec<_>>();
            campaign_shared_families::start_model9_point_stage_trace();
            session.step_outer_turn(PlayerCommand::default(), 0);
            let visits = campaign_shared_families::take_model9_point_stage_trace();
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "Level3 point route turn {turn}: {:?}",
                session.dispatch_events()
            );
            for visit in visits {
                let Some(root) = current_roots
                    .iter()
                    .copied()
                    .find(|root| root.source_slot == visit.before.index)
                else {
                    continue;
                };
                if session.source_arena().handle(root.source_slot) != Some(root)
                    || (visit.before.action, visit.before.record[76], visit.before.record[77])
                        != (79, 2, 1)
                    || (visit.after.action, visit.after.record[76], visit.after.record[77])
                        != (79, 2, 1)
                    || !visit.outcome.moved
                    || !visit.outcome.steered
                {
                    continue;
                }
                assert_eq!(
                    (visit.stage_target.x, visit.stage_target.y),
                    (108 * 256, 194 * 256)
                );
                assert_eq!(visit.before.phase & 7, 0);
                assert!(visit.frozen_model9_slots.contains(&root.source_slot));
                assert!(visit.visited_model9_slots.len() <= visit.frozen_model9_slots.len());
                assert_eq!(
                    visit.visited_model9_slots,
                    visit.frozen_model9_slots[..visit.visited_model9_slots.len()],
                    "source scans a frozen-list prefix, stopping at its first overlapping peer"
                );
                assert!(visit.peers.iter().all(|peer| {
                    visit.visited_model9_slots.contains(&peer.source_slot)
                }));
                assert!(visit.peers.windows(2).all(|pair| {
                    pair[0].source_slot < pair[1].source_slot
                }));
                let mut expected_roll =
                    crate::heading_for_positions(visit.after.position, visit.stage_target) as i16;
                if visit.before.phase & 63 == 0 {
                    let first =
                        campaign_shared_families::next_source_rng16(visit.before.entity_rng);
                    let second = campaign_shared_families::next_source_rng16(first);
                    let sign = 2 * (i32::from(first % 157) / 79) - 1;
                    expected_roll = ((i32::from(expected_roll)
                        + sign * (i32::from(second & 255) + 85)) & 2047) as i16;
                    assert_eq!(visit.after.entity_rng, second);
                    assert_eq!(visit.outcome.rng_draws, 2);
                } else {
                    assert_eq!(visit.after.entity_rng, visit.before.entity_rng);
                    assert_eq!(visit.outcome.rng_draws, 0);
                }
                let width = i32::from(visit.after.array_pitch());
                let peer = visit.peers.iter().find(|peer| {
                    peer.source_id != visit.after.source_id
                        && (i32::from(visit.after.position.x as i16)
                            - i32::from(peer.position.x as i16)).abs() < width
                        && (i32::from(visit.after.position.y as i16)
                            - i32::from(peer.position.y as i16)).abs() < width
                });
                if let Some(peer) = peer {
                    expected_roll = crate::heading_for_positions(
                        peer.position, visit.after.position,
                    ) as i16;
                    assert_eq!(visit.visited_model9_slots.last(), Some(&peer.source_slot));
                } else {
                    assert_eq!(visit.visited_model9_slots.len(), visit.frozen_model9_slots.len());
                }
                assert_eq!(
                    visit.outcome.peer_avoidance_slot,
                    peer.map(|peer| peer.source_slot)
                );
                assert_eq!(visit.after.source_roll(), expected_roll);
                assert_ne!(
                    (visit.before.position.x, visit.before.position.y),
                    (visit.after.position.x, visit.after.position.y)
                );
                moved = Some(root);
                break;
            }
            if moved.is_some() {
                break;
            }
        }
        let root = moved
            .expect("an original Level3 Skeleton naturally emerges and moves on its point route");
        assert!(session.world_objects().map_chains().is_linked(root.source_slot));
        let row = &session.entities()[usize::from(root.source_slot)];
        let sprite = session
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|view| view.entity_index == root.source_slot)
            .expect("original moving Skeleton presentation");
        assert_eq!(
            (sprite.position, sprite.source_id, sprite.render_parameter_index),
            (
                row.position,
                row.source_id,
                campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle
            )
        );
        assert_ne!(session.state_hash(), reset_hash);
    }

    #[test]
    fn ordinary_level_five_skeleton_emergence_follows_current_archer() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::native_world::{Mc2DispatchEvent, RuntimeRelation};

        let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            std::path::PathBuf::from,
        );
        let campaign = CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap())
            .expect("unmodified whole Level5");
        let mut session = campaign.simulation().clone();
        let reset_hash = session.state_hash();
        let roots = session.source_arena().rebuilt_class5_model_slots()[9]
            .iter()
            .map(|&slot| session.source_arena().handle(slot).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(roots.len(), 39);
        assert_eq!(
            session.source_arena().rebuilt_class5_model_slots()[4].len(),
            33
        );
        let route = session.runtime().stage_variables[1];
        assert_eq!(
            (route.kind, route.flags, route.relation),
            (3, 3, RuntimeRelation::AxisScalar(4))
        );
        assert!(roots.iter().all(|root| {
            let row = &session.entities()[usize::from(root.source_slot)];
            row.action == 72 && word(row, 78) == 1
        }));
        ACTOR_STAGE_VISITS.with(|visits| visits.borrow_mut().clear());
        let mut followed = std::collections::BTreeSet::new();
        let mut retained_cache = false;
        let mut moved = false;
        let mut distinguished_point = false;
        for turn in 0..40 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "ordinary actor route turn{turn}: {:?}",
                session.dispatch_events()
            );
            let visits =
                ACTOR_STAGE_VISITS.with(|visits| std::mem::take(&mut *visits.borrow_mut()));
            for visit in visits {
                assert!(roots.contains(&visit.source));
                assert_eq!(
                    session.source_arena().handle(visit.source.source_slot),
                    Some(visit.source)
                );
                assert_eq!((visit.before.record[76], visit.before.record[77]), (1, 3));
                if let Some((target_handle, target)) = visit.target {
                    assert_eq!((target.class, target.model), (5, 4));
                    assert_eq!(word(&visit.after, 78), target_handle.source_slot);
                    assert_eq!(
                        session.source_arena().handle(target_handle.source_slot),
                        Some(target_handle)
                    );
                    assert!(
                        session
                            .creature_identity_for_source_slot(target_handle.source_slot)
                            .is_some_and(
                                |identity| identity.kind == CreatureKind::Archer && identity.living
                            )
                    );
                    followed.insert(visit.source.source_slot);
                    if let Some(heading) = visit.follow_heading {
                        assert_eq!(
                            heading,
                            crate::heading_for_positions(visit.after.position, target.position)
                                as i16,
                            "steering reads the current actor after Skeleton movement"
                        );
                        distinguished_point |= heading
                            != crate::heading_for_positions(
                                visit.after.position,
                                crate::Position { x: 4, y: 0, z: 0 },
                            ) as i16;
                    }
                    moved |= (visit.before.position.x, visit.before.position.y)
                        != (visit.after.position.x, visit.after.position.y);
                }
                retained_cache |= word(&visit.before, 78) != 0
                    && word(&visit.before, 78) == word(&visit.after, 78);
                assert!(
                    session
                        .world_objects()
                        .map_chains()
                        .is_linked(visit.source.source_slot)
                );
                let current = source_target::read(
                    session.source_arena(),
                    Default::default(),
                    visit.source.source_slot,
                )
                .unwrap()
                .unwrap();
                assert_eq!(current.position, visit.after.position);
                assert_eq!(
                    current.relations.stage_relation,
                    Some(word(&visit.after, 78))
                );
                assert_eq!(
                    session.entities()[usize::from(visit.source.source_slot)]
                        .particle_parameter_index,
                    Some(campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle)
                );
            }
            if followed.len() == roots.len() && retained_cache && moved && distinguished_point {
                break;
            }
        }
        assert_eq!(
            followed.len(),
            roots.len(),
            "every genuine reset root emerges into actor follow"
        );
        assert!(retained_cache && moved && distinguished_point);
        let presented_slot = *followed.first().unwrap();
        let row = &session.entities()[usize::from(presented_slot)];
        let sprite = session
            .campaign_entity_presentations(0)
            .unwrap()
            .into_iter()
            .find(|sprite| sprite.entity_index == presented_slot)
            .expect("actual moving Skeleton sprite");
        assert_eq!(
            (
                sprite.position,
                sprite.source_id,
                sprite.render_parameter_index
            ),
            (
                row.position,
                row.source_id,
                campaign_shared_families::MC2_SKELETON_ASSETS.movement_particle
            )
        );
        session.reset();
        assert_eq!(session.state_hash(), reset_hash);
    }

    #[test]
    fn configured_actor_follow_damage_tail_and_route_continuation_preserve_source_order() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
            || std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
            std::path::PathBuf::from,
        );
        let mut campaign =
            CampaignSession::open(package, CampaignSelection::ordinary(5).unwrap()).unwrap();
        for _ in 0..32 {
            let _ = campaign.step(PlayerCommand::default(), 0);
        }
        let session = campaign.simulation();
        let source = session
            .entities()
            .iter()
            .find(|row| {
                row.active
                    && (row.class, row.model, row.action, row.record[77]) == (5, 9, 79, 3)
                    && word(row, 78) != 0
            })
            .unwrap()
            .clone();
        let slot = source.index;
        let target = word(&source, 78);
        let player = session.state.entity_index;
        let particles = &session.session.definition.presentation.particles;
        let parameters = &session.session.definition.presentation.entity_parameters;
        let original_runtime = &session.session.state.live.core.runtime;
        let target_position =
            source_target::read(session.source_arena(), Default::default(), target)
                .unwrap()
                .unwrap()
                .position;
        // Declared near/far and damage exception controls, separate from the
        // ordinary untouched Level5 emergence/follow check above.
        for (damage, near) in [(0, true), (100, true), (1001, true), (1001, false)] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let mut runtime = original_runtime.clone();
            let mut position = target_position;
            position.x = position.x.wrapping_add(if near { 256 } else { 4096 });
            position.z = terrain.ground_height(position);
            let row = &mut arena.entities[usize::from(slot)];
            row.set_position(position);
            row.set_phase(8);
            if damage != 0 {
                row.apply_model76_mailbox(player, damage);
            }
            let models = arena.rebuilt_class5_model_slots();
            step_actor_stage_in_arena(
                &mut arena,
                &runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &models,
                Default::default(),
            )
            .unwrap();
            let row = &arena.entities[usize::from(slot)];
            assert_eq!(row.life, 1000 - i32::from(damage));
            assert_eq!(row.source_upkeep_word_62(), 0);
            if near {
                assert_eq!(
                    (row.action, row.record[77], row.source_word_96()),
                    (74, 10, target),
                    "mode3's near tail still follows hit or lethal common-prefix return"
                );
                assert_eq!(
                    row.particle_parameter_index,
                    Some(campaign_shared_families::MC2_SKELETON_ASSETS.reaction_particle)
                );
            } else {
                assert_eq!(row.action, 76);
            }
            if damage != 0 {
                assert_eq!(
                    (row.position.x, row.position.y),
                    (position.x, position.y),
                    "damage suppresses movement and fresh acquisition"
                );
                assert_eq!(row.word_26(), player);
                if damage == 1001 {
                    assert_eq!(row.word_24(), player);
                }
            }
            if damage == 100 {
                // The actual attack callback leaves a now-distant target;
                // the next shared source prepass restores its original route.
                let mut far = target_position;
                far.x = far.x.wrapping_add(4096);
                far.z = terrain.ground_height(far);
                arena.entities[usize::from(slot)].set_position(far);
                arena.entities[usize::from(slot)].set_phase(25);
                step_alliance_source_slot(
                    &mut arena,
                    &mut terrain,
                    particles,
                    parameters,
                    slot,
                    &models[9],
                    Default::default(),
                )
                .unwrap();
                assert_eq!(arena.entities[usize::from(slot)].action, 73);
                super::super::stage_route::prepare_source_pass(
                    &mut arena,
                    &mut runtime,
                    Default::default(),
                    &[slot],
                )
                .unwrap();
                let resumed = &arena.entities[usize::from(slot)];
                assert_eq!(
                    (
                        resumed.action,
                        resumed.record[76],
                        resumed.record[77],
                        word(resumed, 78)
                    ),
                    (79, 1, 3, 0)
                );
            }
        }
        // Configured linked-life exception: sub_1D8C0 may inherit attacker0,
        // then dereferences the actual sentinel rather than refusing damage.
        // No ordinary package linked-Skeleton producer is claimed here.
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let child = arena.rebuilt_class5_model_slots()[9]
            .iter()
            .copied()
            .find(|child| *child != slot)
            .unwrap();
        let row = &mut arena.entities[usize::from(slot)];
        row.record[77] = 5;
        row.set_phase(9);
        put(row, 56, child);
        let linked = &mut arena.entities[usize::from(child)];
        linked.set_life(999);
        linked.set_damage_result_words(0, 0);
        put(linked, 56, 0);
        let models = arena.rebuilt_class5_model_slots();
        step_actor_stage_in_arena(
            &mut arena,
            original_runtime,
            &mut terrain,
            particles,
            parameters,
            slot,
            &models,
            Default::default(),
        )
        .unwrap();
        let row = &arena.entities[usize::from(slot)];
        assert_eq!(
            (
                row.life,
                row.word_26(),
                row.source_word_96(),
                row.action,
                row.record[77]
            ),
            (999, 0, 0, 74, 10)
        );
        assert_eq!(
            (row.record[69], row.record[70]),
            (arena.entities[0].class, arena.entities[0].model)
        );

        // The direct-pointer union also admits null. It ignores any old
        // cached model-selection relation and takes the no-target wander
        // branch only on the source's sixteen-phase cadence.
        for phase in [8, 16, 17] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let mut runtime = original_runtime.clone();
            runtime.stage_variables[1].flags = 0;
            runtime.stage_variables[1].relation = crate::native_world::RuntimeRelation::Null;
            arena.entities[usize::from(slot)].set_phase(phase);
            let before = arena.entities[usize::from(slot)].clone();
            let models = arena.rebuilt_class5_model_slots();
            step_actor_stage_in_arena(
                &mut arena,
                &runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &models,
                Default::default(),
            )
            .unwrap();
            let after = &arena.entities[usize::from(slot)];
            assert_eq!(
                (
                    after.action,
                    after.record[77],
                    word(after, 78),
                    after.source_word_96()
                ),
                (79, 3, word(&before, 78), before.source_word_96())
            );
            let draws = phase & 15 == 0 && after.control_flags & 0x0004_0000 == 0;
            let expected_rng = if draws {
                campaign_shared_families::next_source_rng16(before.entity_rng)
            } else {
                before.entity_rng
            };
            assert_eq!(after.entity_rng, expected_rng);
            assert_eq!(
                after.source_roll(),
                if draws {
                    before
                        .source_roll()
                        .wrapping_add((expected_rng % 113 + 142) as i16)
                        & 2047
                } else {
                    before.source_roll()
                }
            );
        }
        for relation in [
            crate::native_world::RuntimeRelation::LiveEntity(target),
            crate::native_world::RuntimeRelation::LiveEntityIndex(target),
        ] {
            let mut arena = session.source_arena().clone();
            let mut terrain = session.canonical_terrain().clone();
            let mut runtime = original_runtime.clone();
            runtime.stage_variables[1].flags = 0;
            runtime.stage_variables[1].relation = relation;
            arena.entities[usize::from(slot)].set_phase(8);
            let models = arena.rebuilt_class5_model_slots();
            ACTOR_STAGE_VISITS.with(|visits| visits.borrow_mut().clear());
            step_actor_stage_in_arena(
                &mut arena,
                &runtime,
                &mut terrain,
                particles,
                parameters,
                slot,
                &models,
                Default::default(),
            )
            .unwrap();
            let visits =
                ACTOR_STAGE_VISITS.with(|visits| std::mem::take(&mut *visits.borrow_mut()));
            assert!(visits.iter().any(|visit| {
                visit.target.is_some_and(|(handle, current)| {
                    handle.source_slot == target && (current.class, current.model) == (5, 4)
                })
            }));
        }

        // This configured descriptor cannot select the explicitly unsupported
        // action78. Reject it before damage, motion, RNG or route writes.
        let mut arena = session.source_arena().clone();
        let before = arena.clone();
        let mut terrain = session.canonical_terrain().clone();
        let mut unsupported = parameters.to_vec();
        let descriptor = usize::from(
            source
                .parameter_relation
                .unwrap_or(campaign_shared_families::MC2_SKELETON_ASSETS.descriptor),
        );
        unsupported[descriptor][32] |= 8;
        let models = arena.rebuilt_class5_model_slots();
        let error = step_actor_stage_in_arena(
            &mut arena,
            original_runtime,
            &mut terrain,
            particles,
            &unsupported,
            slot,
            &models,
            Default::default(),
        )
        .unwrap_err();
        assert!(error.contains("unsupported flee action78"));
        assert_eq!(arena, before);
    }

    #[test]
    fn ordinary_level_seven_paid_fireballs_kill_and_reclaim_skeleton() {
        use crate::campaign::{
            CampaignSession,
            schedule::{CurrentOccupant, ScheduleReceipt},
            spec::CampaignSelection,
        };
        use crate::native_world::{EconomyEvent, Mc2DispatchEvent, area_damage};
        use crate::{PlayerCommand, Position};
        use std::{collections::BTreeSet, path::PathBuf};

        let package = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7"),
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
            .expect("whole Level7 owner package")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        let player_handle = session.source_arena().handle(player).unwrap();
        session.apply_carried_spell_families(&[0], Some(0)).unwrap();
        {
            // Declared player-only resources; no source actor state is staged.
            let live = &mut session.session.state.live;
            live.arena
                .objects
                .owner_base_max_mana
                .insert(player, 200_000);
            live.arena
                .objects
                .rebuild_source_owner_max_mana_projection();
            let capacity = live.arena.objects.owner_max_mana_capacity(player);
            live.player_life = 200_000;
            live.shared_spells.set_player_entity_life(200_000);
            live.shared_spells.set_local_player_mana_for_test(200_000);
            let parent = &mut live.arena.entities[usize::from(player)];
            parent.set_life(200_000);
            parent.set_mana(200_000);
            parent.max_mana = capacity;
            parent.record[144..148].copy_from_slice(&capacity.to_le_bytes());
            let parent = parent.clone();
            live.shared_spells
                .sync_player_entity_from_authority(&parent);
            live.shared_spells
                .sync_typed_spell_parent_caches_from_player_entity();
            if let Some(fire) = live.core.context.spell_fire.as_mut() {
                fire.caster.mana = 200_000;
            }
        }
        for _ in 0..256 {
            if session.session.state.live.player_protection_ticks == 0 {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert_eq!(session.session.state.live.player_protection_ticks, 0);
        let switch = session.entities()[279].clone();
        assert_eq!(
            (switch.class, switch.model, switch.action, switch.source_id),
            (11, 0, 0, 19)
        );
        session
            .set_entity_position(player, switch.position)
            .unwrap();
        let mut skeleton = None;
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 279, group: 19, authored_indices, .. }
                    if authored_indices.contains(&454)))
            {
                skeleton = session.creature_runtime_census().roots_of_kind(CreatureKind::Skeleton)
                    .find(|row| row.living && row.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 454 }))
                    .map(|row| row.handle);
                break;
            }
        }
        let skeleton = skeleton.expect("ordinary switch279 publishes Skeleton454");
        assert!(
            session.source_arena().rebuilt_class5_model_slots()[9].contains(&skeleton.source_slot)
        );
        let fire = session.shared_spells().local_player().enabled_spell_holders[0];
        let fire_ui = crate::SOURCE_SPELL_INDEX_MAP
            .iter()
            .position(|family| *family == 0)
            .unwrap() as i8;
        let mut fixed_pose = None;
        let mut paid = BTreeSet::new();
        let mut queued: Option<(Vec<(u16, u32, u16)>, i32)> = None;
        let mut births = BTreeSet::new();
        let mut callbacks = Vec::new();
        let mut fatal = None;
        let mut damage_visits = Vec::new();
        let mut saw_76 = false;
        let mut saw_77 = false;
        let mut sphere = false;
        let mut burst = false;
        let mut hidden = false;
        let mut reclaimed = false;
        let mut following_target_loss = false;
        let mut no_skeleton_kill_increment = false;
        let mut trace = Vec::new();
        for turn in 0..360 {
            let same = session.source_arena().handle(skeleton.source_slot) == Some(skeleton);
            if !same {
                if hidden {
                    reclaimed = true;
                    break;
                }
                panic!("Skeleton generation changed before hide: {trace:?}");
            }
            let before = session.entities()[usize::from(skeleton.source_slot)].clone();
            let mailbox = (
                i32::from_le_bytes(before.record[98..102].try_into().unwrap()),
                u16::from_le_bytes(before.record[102..104].try_into().unwrap()),
            );
            let callback_start = callbacks.len();
            let was_fatal = fatal.is_some();
            let credit_before = session.world_objects().authored_bee_kill_census(player);
            let ready = session.shared_spells().pickup(fire).is_some_and(|holder| {
                holder.active_value == 0
                    && session.shared_spells().player_entity().mana >= holder.max_mana
            });
            let mut command = PlayerCommand::default();
            if fatal.is_none()
                && before.life >= 0
                && ready
                && before.action == 73
                && fixed_pose.is_none()
            {
                // One fixed player-only firing line: left-hand offset is applied
                // by the public command, and the real projectile moves 384 on its first visit.
                let yaw = 0_i16;
                let mut launch = before.position;
                crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 384);
                let mut position = launch;
                let parent = session.shared_spells().player_entity();
                let parent_yaw = yaw
                    .wrapping_sub(session.shared_spells().beyond_sight_auxiliary().next_entity)
                    & 0x07ff;
                crate::move_entity(&mut position, parent_yaw.wrapping_add(512), 0, 256);
                let centre = before.position.z.wrapping_add(before.array_yaw());
                position.z = centre
                    .wrapping_sub(parent.array_fov())
                    .max(
                        session
                            .canonical_terrain()
                            .ground_height(position)
                            .wrapping_add(256),
                    )
                    .max(
                        session
                            .canonical_terrain()
                            .ground_height(launch)
                            .wrapping_add(256),
                    );
                launch.z = position.z.wrapping_add(parent.array_fov());
                let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                    launch,
                    Position {
                        z: centre,
                        ..before.position
                    },
                );
                session
                    .set_entity_position(player, position)
                    .unwrap();
                session.set_level2_player_aim_for_test(yaw, pitch);
                fixed_pose = Some((position, yaw, pitch));
            }
            if fatal.is_none() && before.life >= 0 && ready && fixed_pose.is_some() {
                command = PlayerCommand {
                    opcode: 6,
                    argument_1: fire_ui,
                    flags: 0x40,
                    ..PlayerCommand::default()
                };
            }
            let cost = session.shared_spells().pickup(fire).unwrap().max_mana;
            let event_start = session.world_objects().events().len();
            area_damage::start_effect_damage_trace(skeleton.source_slot);
            area_damage::start_fireball_launch_trace();
            session.start_model9_callback_trace(skeleton);
            session.step_outer_turn(command, 0);
            let visits = session.take_model9_callback_trace();
            let launches = area_damage::take_fireball_launch_trace()
                .into_iter()
                .filter(|launch| launch.2 == player)
                .collect::<Vec<_>>();
            births.extend(area_damage::take_fireball_impact_birth_trace());
            callbacks.extend(area_damage::take_effect_damage_trace());
            for visit in visits {
                assert_eq!(visit.source, skeleton);
                assert_eq!(
                    visit.exit_handle,
                    Some(skeleton),
                    "the original callback must retain its generation"
                );
                assert!(
                    visit.entry_damage_trace_cursor <= visit.exit_damage_trace_cursor
                        && callback_start + visit.exit_damage_trace_cursor <= callbacks.len()
                );
                if visit.entry.life >= 0 && visit.exit.life < visit.entry.life {
                    let consumed = visit.entry.mailbox;
                    assert_eq!(
                        consumed,
                        (crate::spells::fireball::FIREBALL_PAYLOAD, player),
                        "each actual life reduction must consume one player Fireball"
                    );
                    assert_eq!(
                        visit.exit.life,
                        visit.entry.life - crate::spells::fireball::FIREBALL_PAYLOAD
                    );
                    assert_eq!(
                        visit.exit.mailbox.1, 0,
                        "the real callback clears the consumed owner"
                    );
                    let entry_cursor = callback_start + visit.entry_damage_trace_cursor;
                    assert!(entry_cursor <= callbacks.len());
                    let writer = callbacks[..entry_cursor]
                        .iter()
                        .rposition(|receipt| receipt.mailbox_before != receipt.mailbox_after)
                        .expect("a real mailbox writer precedes the callback");
                    assert_eq!(
                        callbacks[writer].mailbox_after,
                        Some(consumed),
                        "the latest writer before the callback supplies the consumed mailbox"
                    );
                    damage_visits.push((writer, visit.entry.life, consumed, visit.exit.life));
                    if visit.exit.life < 0 {
                        assert_eq!(visit.exit.killer, player);
                        fatal = Some((writer, visit.entry.life, consumed, visit.exit.life));
                    }
                }
            }
            for receipt in session.cf10_production_schedule_receipts() {
                let ScheduleReceipt::EpilogueCompleted {
                    slot,
                    original,
                    current: CurrentOccupant::Known { selector, .. },
                    ..
                } = receipt
                else {
                    continue;
                };
                let (Some(before), Some(after)) = (
                    original.observed_player_resources(),
                    selector.observed_player_resources(),
                ) else {
                    continue;
                };
                if slot == fire && !launches.is_empty() {
                    assert!(cost > 0 && queued.is_none());
                    let regen = if before.2 >= 0 {
                        -cost
                    } else {
                        before.2.wrapping_sub(cost)
                    };
                    assert_eq!(
                        (before.0, after.0, after.1, after.2),
                        (player_handle, player_handle, before.1, regen)
                    );
                    queued = Some((launches.clone(), regen));
                } else if slot == player
                    && let Some((_, regen)) = queued.as_ref()
                    && before.0 == player_handle
                    && before.2 == *regen
                {
                    assert_eq!(
                        (after.0, after.1),
                        (
                            player_handle,
                            before.1.wrapping_add(before.2).clamp(0, before.3)
                        )
                    );
                    paid.extend(queued.take().unwrap().0);
                }
            }
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. }))
            );
            let same = session.source_arena().handle(skeleton.source_slot) == Some(skeleton);
            if same {
                let row = &session.entities()[usize::from(skeleton.source_slot)];
                if before.action == 76 {
                    assert_eq!(
                        session.world_objects().authored_bee_kill_census(player),
                        credit_before,
                        "source PreKill excludes model9 from the player kill percentage"
                    );
                    no_skeleton_kill_increment = true;
                }
                if was_fatal {
                    assert!(
                        !session.source_arena().rebuilt_class5_model_slots()[9]
                            .contains(&skeleton.source_slot)
                    );
                    assert!(
                        !session
                            .creature_runtime_census()
                            .roots_of_kind(CreatureKind::Skeleton)
                            .any(|root| root.handle == skeleton && root.living)
                    );
                    following_target_loss = true;
                }
                if fatal.is_some() && row.life < 0 {
                    assert_eq!(row.word_24(), player);
                }
                saw_76 |= row.action == 76;
                saw_77 |= row.action == 77;
                for event in &session.world_objects().events()[event_start..] {
                    if let EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana: 500,
                    } = event
                        && *source_entity_index == skeleton.source_slot
                    {
                        let actual = session
                            .world_objects()
                            .spheres()
                            .iter()
                            .find(|candidate| candidate.id == *sphere_id)
                            .expect("the actual death sphere remains observable on its birth pass");
                        assert_eq!((actual.mana, actual.owner_entity_index), (500, 0));
                        sphere = true;
                    }
                    burst |= matches!(event, EconomyEvent::DeathBurstSpawned { parent_entity_index, .. } if *parent_entity_index == skeleton.source_slot);
                }
                if row.drawing_disabled() {
                    hidden = true;
                    assert!(
                        !session
                            .campaign_entity_presentations(0)
                            .unwrap()
                            .iter()
                            .any(|view| view.entity_index == skeleton.source_slot)
                    );
                }
            } else if hidden {
                reclaimed = true;
                break;
            } else {
                panic!("original Skeleton generation replaced before hide: {trace:?}");
            }
            if turn % 20 == 0 {
                trace.push((
                    turn,
                    before.life,
                    before.action,
                    before.position,
                    mailbox,
                    paid.len(),
                    callbacks.len(),
                ));
            }
        }
        let (fatal_index, before_life, mailbox, after_life) = fatal.expect(&format!(
            "no real fatal hit: pose={fixed_pose:?} trace={trace:?} paid={paid:?}"
        ));
        assert_eq!(mailbox, (crate::spells::fireball::FIREBALL_PAYLOAD, player));
        assert_eq!(
            damage_visits
                .iter()
                .map(|row| (row.1, row.3))
                .collect::<Vec<_>>(),
            [(1000, 750), (750, 500), (500, 250), (250, 0), (0, -250)],
            "five actual single-pulse damage visits produce source-negative life"
        );
        for &(index, _, visit_mailbox, _) in &damage_visits {
            let hit = &callbacks[index];
            let impact = hit
                .source_impact
                .map(|(generation, row)| {
                    (
                        row.source_entity_index,
                        generation,
                        row.parent_entity_index,
                        row.parent_entity_id,
                    )
                })
                .or_else(|| {
                    hit.source_raw_impact
                        .as_ref()
                        .and_then(|(generation, row)| {
                            births
                                .iter()
                                .find(|&&(slot, born, _, _, owner)| {
                                    slot == row.index
                                        && born == *generation
                                        && owner == row.source_id
                                })
                                .map(|&(_, _, parent, _, owner)| {
                                    (row.index, *generation, parent, owner)
                                })
                        })
                });
            let (slot, generation, parent, owner) = impact.expect("actual fatal impact source");
            assert!(
                hit.target_slot == skeleton.source_slot
                    && hit.target_generation == skeleton.generation
                    && hit.source_slot == Some(slot)
                    && owner == player
                    && hit.pulse.owner == player
                    && hit.pulse.payload == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                    && hit.pulse.selector == (u8::MAX, u8::MAX)
                    && births.iter().any(|&(s, g, p, pg, o)| (s, g, p, o)
                        == (slot, generation, parent, owner)
                        && paid.contains(&(p, pg, o)))
                    && hit.mailbox_after == Some(visit_mailbox)
                    && hit
                        .mailbox_before
                        .zip(hit.mailbox_after)
                        .is_some_and(|(before, after)| {
                            after
                                == (
                                    if before.1 == 0 {
                                        crate::spells::fireball::FIREBALL_PAYLOAD
                                    } else {
                                        before
                                            .0
                                            .wrapping_add(crate::spells::fireball::FIREBALL_PAYLOAD)
                                    },
                                    player,
                                )
                        })
                    && hit.target.is_some_and(|target| {
                        crate::combat::collision::source_entities_overlap(
                            hit.pulse.position,
                            hit.pulse.half_width,
                            hit.pulse.vertical_offset,
                            hit.pulse.half_height,
                            target.position,
                            target.shape.half_width,
                            target.shape.vertical_offset,
                            target.shape.half_height,
                        )
                    }),
                "each mailbox must originate at a paid, generation-matched real impact: hit={hit:?} paid={paid:?}"
            );
        }
        assert_eq!(damage_visits.last().map(|row| row.0), Some(fatal_index));
        assert!(
            before_life >= 0
                && after_life < 0
                && saw_76
                && saw_77
                && sphere
                && burst
                && hidden
                && reclaimed
                && following_target_loss
                && no_skeleton_kill_increment,
            "source death and following reclaim: 76={saw_76} 77={saw_77} sphere={sphere} burst={burst} hidden={hidden} reclaimed={reclaimed} target_loss={following_target_loss} no_kill_increment={no_skeleton_kill_increment} trace={trace:?}"
        );
        assert!(
            !session.source_arena().rebuilt_class5_model_slots()[9].contains(&skeleton.source_slot)
        );
        assert!(
            !session
                .creature_runtime_census()
                .roots_of_kind(CreatureKind::Skeleton)
                .any(|row| row.handle == skeleton && row.living)
        );
        assert_ne!(
            session.source_arena().handle(skeleton.source_slot),
            Some(skeleton)
        );
    }

    #[test]
    fn ordinary_level_seven_skeleton_arrow_damages_player() {
        use crate::PlayerCommand;
        use crate::campaign::{CampaignSession, spec::CampaignSelection};
        use crate::native_world::{EconomyEvent, Mc2DispatchEvent};
        use std::{collections::BTreeMap, path::PathBuf};

        let package = std::env::var_os("MC_LEVEL7_HOUSE_PACKAGE").map_or_else(
            || {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../private/generated/settlement-20261105-integration/owner-collision-closure-v4/level7")
            },
            PathBuf::from,
        );
        let mut session = CampaignSession::open(package, CampaignSelection::ordinary(7).unwrap())
            .expect("whole Level7 owner package")
            .simulation()
            .clone();
        let player = session.state.entity_index;
        let player_handle = session.source_arena().handle(player).unwrap();
        for _ in 0..256 {
            if session.session.state.live.player_protection_ticks == 0 {
                break;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
        }
        assert_eq!(session.session.state.live.player_protection_ticks, 0);
        let trigger = session.entities()[279].clone();
        assert_eq!(
            (trigger.class, trigger.model, trigger.source_id),
            (11, 0, 19)
        );
        session
            .set_entity_position(player, trigger.position)
            .unwrap();
        let mut roots = BTreeMap::new();
        let mut selected = None;
        for _ in 0..32 {
            session.step_outer_turn(PlayerCommand::default(), 0);
            if session.dispatch_events().iter().any(|event| matches!(event,
                Mc2DispatchEvent::AuthoredGroupActivated { source_slot: 279, group: 19, authored_indices, .. }
                    if authored_indices.contains(&454)))
            {
                for root in session.creature_runtime_census().roots_of_kind(CreatureKind::Skeleton) {
                    if root.living && matches!(root.origin, CreatureRootOrigin::AuthoredRecord {
                        authored_record: 430..=445 | 453..=461
                    }) {
                        roots.insert(root.handle.source_slot, root.handle);
                        if root.origin == (CreatureRootOrigin::AuthoredRecord { authored_record: 454 }) {
                            selected = Some(root.handle);
                        }
                    }
                }
                break;
            }
        }
        let selected = selected.expect("actual switch279 publishes Skeleton454");
        let source = &session.entities()[usize::from(selected.source_slot)];
        let mut position = source.position;
        crate::move_entity(&mut position, source.yaw, 0, 1536);
        position.z = position.z.max(
            session
                .canonical_terrain()
                .ground_height(position)
                .wrapping_add(256),
        );
        session
            .set_entity_position(player, position)
            .unwrap();
        let life_before = session.canonical_player_life_for_test();
        let _ = take_skeleton_arrow_launches();
        let _ = session.take_archer_child_damage_receipts();
        let mut launches = BTreeMap::new();
        let mut accepted = None;
        let mut intercepted = false;
        for turn in 0..240 {
            if turn >= 48
                && !intercepted
                && accepted.is_none()
                && let Some(arrow) = session
                    .world_objects()
                    .authored_class5_archer_children()
                    .iter()
                    .find(|arrow| {
                        arrow.active
                            && arrow.drawing_enabled
                            && arrow.word_0x96 == player
                            && launches
                                .contains_key(&(arrow.source_entity_index, arrow.slot_generation))
                    })
                    .copied()
            {
                // Player-only interception of an already published arrow.
                let mut position = arrow.position;
                crate::move_entity(&mut position, arrow.yaw, arrow.pitch, arrow.actual_speed);
                session
                    .set_entity_position(player, position)
                    .unwrap();
                intercepted = true;
            }
            session.step_outer_turn(PlayerCommand::default(), 0);
            assert!(
                session
                    .dispatch_events()
                    .iter()
                    .all(|event| !matches!(event, Mc2DispatchEvent::Error { .. })),
                "turn {turn}: {:?}",
                session.dispatch_events()
            );
            for launch in take_skeleton_arrow_launches() {
                if roots.get(&launch.parent.source_slot) == Some(&launch.parent) {
                    assert_eq!(
                        (
                            launch.source_class,
                            launch.model,
                            launch.particle,
                            launch.payload
                        ),
                        (
                            9,
                            13,
                            campaign_shared_families::MC2_SKELETON_ASSETS.arrow_particle,
                            crate::level_definition::SKELETON_CLASS_PROPERTIES.arrow_damage
                        )
                    );
                    launches.insert((launch.child.source_slot, launch.child.generation), launch);
                }
            }
            for receipt in session.take_archer_child_damage_receipts() {
                let key = (receipt.child.source_slot, receipt.child.generation);
                let payload = crate::level_definition::SKELETON_CLASS_PROPERTIES.arrow_damage;
                let expected = if receipt.mailbox_before.1 == 0 {
                    i32::from(payload)
                } else {
                    receipt.mailbox_before.0.wrapping_add(i32::from(payload))
                };
                if launches.get(&key).is_some_and(|launch| {
                    receipt.parent == Some(launch.parent)
                        && launch.target == player
                        && launch.attacker == receipt.attacker
                }) && receipt.target == player_handle
                    && receipt.payload == payload
                    && receipt.mailbox_after == (expected, receipt.attacker)
                {
                    accepted = Some(receipt);
                }
            }
            if accepted.is_some_and(|receipt| session.world_objects().events().get(receipt.event_cursor..)
                .is_some_and(|events| events.iter().any(|event| matches!(event,
                    EconomyEvent::DamageApplied { target_entity_index, attacker_entity_index, damage, .. }
                        if *target_entity_index == player && *attacker_entity_index == receipt.attacker
                            && *damage == i32::from(crate::level_definition::SKELETON_CLASS_PROPERTIES.arrow_damage)))))
            {
                assert!(session.canonical_player_life_for_test() < life_before);
                return;
            }
        }
        panic!(
            "ordinary Skeleton arrow did not reach player: roots={roots:?} launches={launches:?} accepted={accepted:?} intercepted={intercepted} life={}->{}",
            life_before,
            session.canonical_player_life_for_test()
        );
    }

    #[test]
    fn ordinary_skeleton_impact_attack_and_expiry_keep_source_lifecycle() {
        let session = crate::native_world::tests::level_two_campaign_session();
        let mut arena = session.source_arena().clone();
        let mut terrain = session.canonical_terrain().clone();
        let particles = &session.session.definition.presentation.particles;
        let parameters = &session.session.definition.presentation.entity_parameters;
        let parent = session.state.entity_index;
        let enemy = session
            .goats()
            .iter()
            .find(|goat| goat.active && goat.life > 0)
            .unwrap()
            .entity_index;
        let position = arena.entities[usize::from(enemy)].position;
        let slot = arena
            .allocate_authored_skeleton_raw(
                999,
                position,
                1_000,
                None,
                &mut terrain,
                particles,
                &parameters[80],
            )
            .unwrap()
            .unwrap();
        let handle = arena.handle(slot).unwrap();
        let effect =
            crate::native_world::alliance_spell::construct_impact(&mut arena, &mut terrain)
                .unwrap();
        let row = &mut arena.entities[usize::from(effect)];
        row.source_id = parent;
        put(row, 30, parent);
        row.set_source_byte_46(32);
        row.set_subspell_index(40);
        row.set_source_word_96(slot);
        let impact =
            crate::native_world::alliance_spell::step_impact(&mut arena, effect, &[slot]).unwrap();
        assert_eq!(impact.affected_entities, [slot]);
        let acquired = arena.clone();
        put(&mut arena.entities[usize::from(parent)], 154, enemy);
        let stage = step_alliance_source_slot(
            &mut arena,
            &mut terrain,
            particles,
            parameters,
            slot,
            &[slot],
            Default::default(),
        )
        .unwrap();
        assert_eq!(stage.feedback, [(parent, 24)]);
        assert_eq!(arena.entities[usize::from(slot)].action, 74);
        assert_eq!(arena.entities[usize::from(slot)].source_word_96(), enemy);
        assert_eq!(
            arena.entities[usize::from(slot)].particle_parameter_index,
            Some(202)
        );
        let attack_ready = arena.clone();
        // Select the source scan cadence explicitly. The owned arrow then
        // enters the same real action13 arena used by ordinary Archers.
        arena.entities[usize::from(slot)].set_phase(0);
        step_alliance_source_slot(
            &mut arena,
            &mut terrain,
            particles,
            parameters,
            slot,
            &[slot],
            Default::default(),
        )
        .unwrap();
        let arrow = arena
            .objects
            .authored_class5_archer_children
            .iter()
            .find(|arrow| arrow.parent_entity_index == slot)
            .expect("real Skeleton arrow");
        assert_eq!((arrow.source_class, arrow.model, arrow.action), (9, 13, 13));
        assert_eq!((arrow.particle_index, arrow.subspell_index), (203, 400));
        assert_eq!(
            (arrow.fov, arrow.shift_rot_x, arrow.shift_rot_y),
            (0, 44, 60)
        );
        assert_eq!((arrow.word_0x96, arrow.entity_id), (enemy, slot));
        assert!(arena.handle(arrow.source_entity_index).is_some());

        // Controlled allocator pressure exercises the real replacement stack.
        // The current callback address can become the shot; no old Skeleton
        // packet may overwrite it, and the source exit tail targets the arrow.
        let mut replaced = attack_ready.clone();
        let mut replaced_world = terrain.clone();
        for row in replaced.entities.iter_mut() {
            row.set_control_flags(
                row.control_flags & !crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
            );
        }
        replaced.objects.exhaust_new_event_capacity_for_test();
        let actor = &mut replaced.entities[usize::from(slot)];
        actor.set_control_flags(
            actor.control_flags | crate::campaign::source_record::SOURCE_REPLACEABLE_FLAG,
        );
        actor.set_phase(0);
        replaced.rebuild_free_arena(&[]);
        replaced.objects.exhaust_new_event_capacity_for_test();
        step_alliance_source_slot(
            &mut replaced,
            &mut replaced_world,
            particles,
            parameters,
            slot,
            &[slot],
            Default::default(),
        )
        .unwrap();
        assert_ne!(replaced.handle(slot), Some(handle));
        let current = replaced
            .objects
            .authored_class5_archer_children
            .iter()
            .find(|child| child.source_entity_index == slot)
            .expect("callback address is now an arrow");
        assert_eq!(
            (current.source_class, current.model, current.action),
            (9, 13, 13)
        );
        assert_eq!(
            (
                current.particle_index,
                current.subspell_index,
                current.word_0x96,
                current.dword_0x10
            ),
            (201, 400, 0, 50)
        );
        assert_eq!(
            current.position,
            crate::Position {
                z: (particles[195].speed / 2).wrapping_mul(2) as i16,
                ..crate::Position::default()
            }
        );
        assert_eq!((current.xtype, current.xsubtype), (3, u8::MAX));

        let mut reused_target = attack_ready;
        let mut target_world = terrain.clone();
        crate::world::terrain::cave_features::reclaim(&mut reused_target, &mut target_world, enemy);
        reused_target.entities[usize::from(slot)].set_phase(0);
        step_alliance_source_slot(
            &mut reused_target,
            &mut target_world,
            particles,
            parameters,
            slot,
            &[slot],
            Default::default(),
        )
        .unwrap();
        let current = reused_target
            .objects
            .authored_class5_archer_children
            .iter()
            .find(|child| child.source_entity_index == enemy)
            .expect("reclaimed selected address becomes the shot");
        assert_eq!((current.xtype, current.xsubtype), (9, 13));
        assert_eq!(reused_target.handle(slot), Some(handle));

        for parent_case in ["free", "reused", "dead"] {
            let mut controlled = acquired.clone();
            let mut world = terrain.clone();
            if parent_case != "dead" {
                crate::world::terrain::cave_features::reclaim(&mut controlled, &mut world, parent);
                if parent_case == "reused" {
                    assert_eq!(
                        controlled.allocate_source_slot_with_terrain(&mut world),
                        Some(parent)
                    );
                    let mut replacement =
                        crate::world::terrain::cave_features::new_event(parent, 9, position);
                    replacement.class = 3;
                    replacement.record[67] = 3;
                    replacement.set_life(100);
                    controlled.entities[usize::from(parent)] = replacement;
                }
            } else {
                controlled.entities[usize::from(parent)].set_life(0);
            }
            controlled.entities[usize::from(parent)].set_source_word_96(0);
            controlled.entities[usize::from(slot)].set_source_word_96(0);
            step_alliance_source_slot(
                &mut controlled,
                &mut world,
                particles,
                parameters,
                slot,
                &[slot],
                Default::default(),
            )
            .unwrap();
            assert_eq!(
                controlled.entities[usize::from(slot)].record[77],
                if parent_case == "dead" { 10 } else { 14 },
                "{parent_case}"
            );
            assert_eq!(controlled.handle(slot), Some(handle));
        }
        let mut expired = acquired;
        put(&mut expired.entities[usize::from(slot)], 50, 1);
        step_alliance_source_slot(
            &mut expired,
            &mut terrain,
            particles,
            parameters,
            slot,
            &[slot],
            Default::default(),
        )
        .unwrap();
        let row = &expired.entities[usize::from(slot)];
        assert_eq!(
            (row.record[77], word(row, 44), row.source_word_96()),
            (10, 0, 0)
        );
        assert_eq!(row.control_flags & 0x0600_0000, 0);
        assert!(!row.drawing_disabled());
        assert_eq!(expired.handle(slot), Some(handle));
    }
}
