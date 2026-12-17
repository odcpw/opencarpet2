//! Opening mission Firefly patrol, pursuit, and firing callbacks.

use crate::campaign::mc2_rules::firefly::{
    FIREFLY_ATTACK_ACTION, FIREFLY_CONTACT_RANGE, FIREFLY_FIREBALL_LIFETIME_TICKS,
    FIREFLY_FIREBALL_SPEED, FIREFLY_LINKED_ACTION, FIREFLY_ROAM_ACTION, FIREFLY_STAGE_TARGET,
    FireflyFireballProjectile,
};
use crate::combat::collision::{distance_3d_wrapped, squared_wrapping_xy_distance};
use crate::{
    FlightState, FlightWorld, Position, angle_distance, heading_for_positions, legacy_sqrt,
    move_entity, pitch_for_delta,
};

use super::actor_motion::{
    apply_creature_wander, apply_same_model_separation, move_firefly, move_firefly_altitude_toward,
};
use super::source_views::source_view;
use super::targeting::TargetingSourceLists;
use super::{Level1MissionState, next_rng16};
use crate::level_definition::FIREFLY_CLASS_PROPERTIES;
use crate::{
    campaign::source_record::SourceEntityView,
    level1_mission::actors::{Level1Actor, Level1ActorKind},
};

pub(super) fn step_firefly_stage_patrol<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    actor_views: &[Level1Actor],
) {
    move_firefly(actor, world);
    if actor.phase & 7 != 0 {
        return;
    }

    actor.desired_heading =
        i16::try_from(heading_for_positions(actor.position, FIREFLY_STAGE_TARGET))
            .expect("Firefly heading is 11-bit");
    if actor.phase & 0x3f == 0 {
        apply_creature_wander(actor);
    }
    apply_same_model_separation(actor, actor_views, 85);
}

pub(super) fn step_firefly_roam<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    _player: &FlightState,
    actor_views: &[Level1Actor],
    source_views: &[SourceEntityView],
    targeting_lists: &TargetingSourceLists,
) {
    move_firefly(actor, world);
    if actor.phase % FIREFLY_CLASS_PROPERTIES.scan_period != 0 {
        return;
    }
    apply_creature_wander(actor);

    let range_squared = u32::from(FIREFLY_CLASS_PROPERTIES.target_range).pow(2);
    let mut player_target = None;
    let mut player_distance = u32::MAX;
    for source_entity_index in targeting_lists.players() {
        let Some(candidate) = source_view(source_views, source_entity_index) else {
            continue;
        };
        if candidate.source_id == actor.owner_id.cast_unsigned()
            || candidate.control_flags & 0x20 != 0
        {
            continue;
        }
        let distance = squared_wrapping_xy_distance(actor.position, candidate.position);
        let heading = heading_for_positions(actor.position, candidate.position);
        if distance <= range_squared
            && angle_distance(i32::from(actor.yaw), heading)
                < FIREFLY_CLASS_PROPERTIES.target_half_angle
            && distance < player_distance
        {
            player_target = Some(candidate.source_entity_index);
            player_distance = distance;
        }
    }
    if let Some(target_entity_index) = player_target {
        actor.target_entity_index = target_entity_index;
        actor.linked_entity_index = 0;
        actor.stage_var_2 = 10;
        actor.action = FIREFLY_ATTACK_ACTION;
        actor.attack_substate = 0;
        return;
    }

    let mut linked = None;
    let mut linked_distance = u32::MAX;
    for source_entity_index in targeting_lists.class_5_model(actor.model) {
        let Some(candidate) = actor_views
            .iter()
            .find(|candidate| candidate.source_entity_index == source_entity_index)
        else {
            continue;
        };
        if candidate.kind != Level1ActorKind::Firefly
            || !candidate.active
            || candidate.life < 0
            || candidate.source_entity_index == actor.source_entity_index
            || candidate.linked_entity_index != 0
        {
            continue;
        }
        let distance = squared_wrapping_xy_distance(actor.position, candidate.position);
        let heading = heading_for_positions(actor.position, candidate.position);
        if distance <= range_squared
            && angle_distance(i32::from(actor.yaw), heading)
                < FIREFLY_CLASS_PROPERTIES.target_half_angle
            && distance < linked_distance
        {
            linked = Some(candidate.source_entity_index);
            linked_distance = distance;
        }
    }
    if let Some(source_entity_index) = linked {
        actor.linked_entity_index = source_entity_index;
        actor.action = FIREFLY_LINKED_ACTION;
    }
}

pub(super) fn step_firefly_linked<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    actor_views: &[Level1Actor],
) {
    move_firefly(actor, world);
    if actor.phase % FIREFLY_CLASS_PROPERTIES.scan_period != 0 {
        return;
    }
    let Some(peer) = actor_views.iter().find(|candidate| {
        candidate.source_entity_index == actor.linked_entity_index
            && candidate.active
            && candidate.life >= 0
            && candidate.class == actor.class
            && candidate.model == actor.model
    }) else {
        leave_firefly_attack(actor);
        return;
    };

    match peer.action.wrapping_sub(152) {
        0 | 1 => {}
        2 => {
            actor.target_entity_index = peer.target_entity_index;
            actor.linked_entity_index = 0;
            actor.stage_var_2 = 10;
            actor.action = FIREFLY_ATTACK_ACTION;
            actor.attack_substate = 0;
            return;
        }
        3 => actor.linked_entity_index = peer.linked_entity_index,
        _ => {
            leave_firefly_attack(actor);
            return;
        }
    }
    let Some(linked) = actor_views
        .iter()
        .find(|candidate| candidate.source_entity_index == actor.linked_entity_index)
    else {
        leave_firefly_attack(actor);
        return;
    };
    actor.desired_heading = i16::try_from(heading_for_positions(actor.position, linked.position))
        .expect("Firefly linked heading is 11-bit");
    apply_same_model_separation(actor, actor_views, 256);
    actor.actual_speed = peer.actual_speed.wrapping_add(peer.max_speed);
}

pub(super) fn step_firefly_attack<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    player: &FlightState,
    actor_views: &[Level1Actor],
    projectile_id: u32,
) -> (Option<FireflyFireballProjectile>, Option<u16>, i32) {
    move_firefly(actor, world);
    if actor.target_entity_index != player.entity_index || actor.target_entity_index == 0 {
        leave_firefly_attack(actor);
        return (None, None, 0);
    }

    let mut projectile = None;
    let mut charge_sound = None;
    let mut contact_damage = 0;
    loop {
        match actor.attack_substate {
            0 => {
                actor.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
                actor.attack_substate = 1;
            }
            1 => {
                actor.entity_rng = next_rng16(actor.entity_rng);
                let orbit_yaw = player.yaw.wrapping_sub(256).wrapping_add(
                    i16::try_from((u32::from(actor.entity_rng % 90) << 11) / 360)
                        .expect("Firefly orbit delta fits i16"),
                ) & 0x07ff;
                let mut point = player.position;
                move_entity(&mut point, orbit_yaw, 0, 2_048);
                if distance_3d_wrapped(actor.position, point) <= 1_280 {
                    actor.attack_substate = 2;
                    continue;
                }
                actor.desired_heading = i16::try_from(heading_for_positions(actor.position, point))
                    .expect("Firefly orbit heading is 11-bit");
                if actor.phase & 3 == 0 {
                    apply_same_model_separation(actor, actor_views, 85);
                }
                break;
            }
            2 => {
                actor.actual_speed = FIREFLY_CLASS_PROPERTIES.maximum_speed;
                actor.entity_rng = next_rng16(actor.entity_rng);
                actor.state_value =
                    i32::from(player.position.z) + i32::from(actor.entity_rng & 0x03ff);
                actor.attack_substate = 3;
            }
            3 => {
                actor.desired_heading =
                    i16::try_from(heading_for_positions(actor.position, player.position))
                        .expect("Firefly tracking heading is 11-bit");
                if actor.phase & 3 != 0 {
                    break;
                }
                apply_same_model_separation(actor, actor_views, 85);
                let mut point = player.position;
                move_entity(&mut point, player.yaw, 0, 2_048);
                if distance_3d_wrapped(actor.position, point) > 1_280 {
                    actor.attack_substate = 0;
                    break;
                }
                actor.entity_rng = next_rng16(actor.entity_rng);
                let maneuver = actor.entity_rng % 287;
                if maneuver == 0 {
                    actor.attack_substate = 4;
                } else if maneuver & 0x1f == 0 {
                    actor.attack_substate = 7;
                }
                if maneuver & 3 == 0 {
                    move_firefly_altitude_toward(actor, actor.state_value);
                }
                break;
            }
            4 => {
                actor.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
                actor.attack_substate = 5;
            }
            5 => {
                if actor.phase & 3 == 0 {
                    actor.desired_heading =
                        i16::try_from(heading_for_positions(actor.position, player.position))
                            .expect("Firefly firing heading is 11-bit");
                    apply_same_model_separation(actor, actor_views, 85);
                }
                if actor.phase % FIREFLY_CLASS_PROPERTIES.scan_period == 0 {
                    if distance_3d_wrapped(actor.position, player.position)
                        < u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
                    {
                        projectile = Some(spawn_firefly_fireball(
                            actor,
                            player.position,
                            projectile_id,
                        ));
                    } else {
                        actor.attack_substate = 6;
                    }
                }
                break;
            }
            6 => {
                leave_firefly_attack(actor);
                break;
            }
            7 => {
                actor.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed.saturating_mul(3);
                actor.entity_rng = next_rng16(actor.entity_rng);
                charge_sound = Some(crate::native_world::creatures::firefly::MC2_FIREFLY_ASSETS.charge_sound_base + (actor.entity_rng & 1));
                actor.state_value = crate::native_world::creatures::firefly::FIREFLY_CHARGE_DURATION;
                actor.attack_substate = 8;
            }
            8 | 9 => {
                actor.state_value -= 1;
                if actor.state_value == 0 {
                    actor.attack_substate = 0;
                    break;
                }
                if actor.phase & 3 == 0 && actor.state_value > 16 {
                    actor.desired_heading =
                        i16::try_from(heading_for_positions(actor.position, player.position))
                            .expect("Firefly charge heading is 11-bit");
                    apply_same_model_separation(actor, actor_views, 85);
                }
                move_firefly_altitude_toward(actor, i32::from(player.position.z));
                if actor.attack_substate == 8
                    && distance_3d_wrapped(actor.position, player.position) < FIREFLY_CONTACT_RANGE
                {
                    contact_damage = i32::from(FIREFLY_CLASS_PROPERTIES.contact_damage);
                    actor.attack_substate = 9;
                }
                if actor.phase % FIREFLY_CLASS_PROPERTIES.scan_period == 0
                    && distance_3d_wrapped(actor.position, player.position)
                        >= u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
                {
                    actor.attack_substate = 6;
                }
                break;
            }
            _ => {
                actor.attack_substate = 0;
                break;
            }
        }
    }
    (projectile, charge_sound, contact_damage)
}

pub(super) fn spawn_firefly_fireball(
    actor: &Level1Actor,
    target: Position,
    id: u32,
) -> FireflyFireballProjectile {
    let angle_origin = actor.position;
    let horizontal = legacy_sqrt(squared_wrapping_xy_distance(angle_origin, target));
    let yaw = i16::try_from(heading_for_positions(angle_origin, target))
        .expect("Firefly fireball heading is 11-bit");
    let pitch = pitch_for_delta(
        i32::try_from(horizontal).expect("legacy XY distance fits i32"),
        i32::from(target.z.wrapping_sub(angle_origin.z)),
    );
    let mut position = actor.position;
    position.z = position.z.wrapping_add(actor.collision_half_height);
    FireflyFireballProjectile {
        id,
        source_entity_index: 0,
        owner_entity_index: actor.source_entity_index,
        target_entity_index: actor.target_entity_index,
        position,
        yaw,
        pitch,
        speed: FIREFLY_FIREBALL_SPEED,
        life_ticks: FIREFLY_FIREBALL_LIFETIME_TICKS,
        payload: i32::from(FIREFLY_CLASS_PROPERTIES.ranged_damage),
        active: true,
    }
}

pub(super) fn leave_firefly_attack(actor: &mut Level1Actor) {
    actor.action = FIREFLY_ROAM_ACTION;
    actor.actual_speed = FIREFLY_CLASS_PROPERTIES.minimum_speed;
    actor.target_entity_index = 0;
    actor.linked_entity_index = 0;
    actor.stage_var_2 = 1;
    actor.attack_substate = 0;
}

impl Level1MissionState {
    pub(super) fn advance_firefly_stage_rows(&mut self) {
        // `UpdateEntities_57730` runs `sub_12500` for stage-bound creatures
        // before their ordinary per-entity action dispatch. Level 1 row 8 is
        // stage type 1: reaching both signed, wrapping axes within 2,048 clears
        // the stage binding and selects model action `8 * 19 + 1 == 153`.
        // Doing this in `begin_source_turn` lets action 153 dispatch on the
        // same source turn, matching that source ordering.
        for actor in &mut self.actors {
            if !actor.active
                || actor.kind != Level1ActorKind::Firefly
                || actor.stage_var_1 != 8
                || actor.stage_var_2 != 1
            {
                continue;
            }
            let delta_x = i32::from(
                FIREFLY_STAGE_TARGET
                    .x
                    .wrapping_sub(actor.position.x)
                    .cast_signed(),
            )
            .abs();
            let delta_y = i32::from(
                FIREFLY_STAGE_TARGET
                    .y
                    .wrapping_sub(actor.position.y)
                    .cast_signed(),
            )
            .abs();
            if delta_x > 2_048 || delta_y > 2_048 {
                continue;
            }
            actor.stage_var_1 = 0;
            actor.stage_var_2 = 0;
            actor.linked_entity_index = 0;
            actor.action = FIREFLY_ROAM_ACTION;
        }
    }
}
