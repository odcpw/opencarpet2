//! Opening mission Archer targeting, movement, and callbacks.

use crate::campaign::mc2_rules::archer::{
    ARCHER_ACQUISITION_CADENCE, ARCHER_ACTION, ARCHER_ARROW_LIFETIME_TICKS, ARCHER_ARROW_PAYLOAD,
    ARCHER_ARROW_SPEED, ARCHER_ATTACK_BASE_TMAP_A, ARCHER_ATTACK_BASE_TMAP_B,
    ARCHER_ATTACK_LOGICAL_HEIGHT_B, ARCHER_ATTACK_RENDER_INDEX_A, ARCHER_ATTACK_RENDER_INDEX_B,
    ARCHER_BASE_TMAP, ARCHER_DECISION_CADENCE, ARCHER_LIFE, ARCHER_LOGICAL_HEIGHT, ARCHER_RANGE,
    ARCHER_RENDER_INDEX, ARCHER_VIEW_HALF_ANGLE, ArcherArrowProjectile,
};
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, resolved_mana_owner_entity_index};
use crate::combat::collision::{distance_3d_wrapped, squared_wrapping_xy_distance};
use crate::ground_creature_motion::relax_to_terrain;
use crate::{
    FlightState, FlightWorld, angle_distance, heading_for_positions, legacy_sqrt, pitch_for_delta,
};

use super::actor_motion::{move_archer, move_resident_archer};
use super::events::Level1MissionEvent;
use super::projectiles::Level1Projectile;
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::source_views::source_view;
use super::targeting::TargetingSourceLists;
use super::{Level1MissionState, next_rng16};
use crate::house::{HOUSE_CLASS, HOUSE_MODEL};
use crate::native_world::creatures::settlements::DynamicResidentState;
use crate::{
    campaign::source_record::{SourceEntityAuthority, SourceEntityView},
    level1_mission::actors::{Level1Actor, Level1ActorKind},
    world::settlement::SettlementEffect,
};

/// Consume the source mailbox in its exact field order: test attacker, subtract
/// the pending damage, copy the attacker to the current-attacker field, then
/// clear only the attacker word. The damage dword is source-retained and is
/// inert until a later nonzero attacker arms it again.
pub(super) fn consume_dynamic_archer_mailbox(resident: &mut DynamicResidentState) -> Option<u16> {
    if resident.pending_attacker == 0 {
        resident.current_attacker = 0;
        return None;
    }
    let attacker = resident.pending_attacker;
    resident.life = resident.life.wrapping_sub(resident.pending_damage);
    resident.current_attacker = attacker;
    resident.pending_attacker = 0;
    Some(attacker)
}

pub(super) fn archer_attack_pose(entity_rng: u16) -> (u16, u16, u16, u16) {
    let entity_rng = next_rng16(entity_rng);
    if entity_rng % 20 <= 10 {
        (
            entity_rng,
            ARCHER_ATTACK_RENDER_INDEX_B,
            ARCHER_ATTACK_BASE_TMAP_B,
            ARCHER_ATTACK_LOGICAL_HEIGHT_B,
        )
    } else {
        (
            entity_rng,
            ARCHER_ATTACK_RENDER_INDEX_A,
            ARCHER_ATTACK_BASE_TMAP_A,
            ARCHER_LOGICAL_HEIGHT,
        )
    }
}

pub(super) fn enter_dynamic_archer_attack_pose(resident: &mut DynamicResidentState) {
    let (rng, render_parameter_index, base_tmap, logical_height) =
        archer_attack_pose(resident.entity_rng);
    resident.entity_rng = rng;
    resident.actual_speed = 0;
    resident.render_parameter_index = render_parameter_index;
    resident.base_tmap = base_tmap;
    resident.logical_height = logical_height;
    resident.collision_vertical_offset =
        crate::native_world::creatures::archer::collision_vertical_offset(render_parameter_index);
}

pub(super) fn leave_dynamic_archer_attack_pose(resident: &mut DynamicResidentState) {
    resident.action = ARCHER_ACTION;
    resident.target_entity_index = 0;
    restore_dynamic_archer_idle_pose(resident);
}

pub(super) fn restore_dynamic_archer_idle_pose(resident: &mut DynamicResidentState) {
    resident.actual_speed = resident.minimum_speed;
    resident.render_parameter_index = ARCHER_RENDER_INDEX;
    resident.base_tmap = ARCHER_BASE_TMAP;
    resident.logical_height = ARCHER_LOGICAL_HEIGHT;
    resident.collision_vertical_offset =
        crate::native_world::creatures::archer::collision_vertical_offset(ARCHER_RENDER_INDEX);
}

pub(super) fn apply_dynamic_archer_separation(
    resident: &mut DynamicResidentState,
    source_views: &[SourceEntityView],
) {
    if let Some(nearby) = source_views.iter().copied().find(|candidate| {
        candidate.active
            && candidate.life >= 0
            && (candidate.class, candidate.model) == (resident.class, resident.model)
            && candidate.source_entity_index != resident.source_entity_index
            && i32::from(
                candidate
                    .position
                    .x
                    .wrapping_sub(resident.position.x)
                    .cast_signed(),
            )
            .abs()
                < i32::from(resident.collision_half_width)
            && i32::from(
                candidate
                    .position
                    .y
                    .wrapping_sub(resident.position.y)
                    .cast_signed(),
            )
            .abs()
                < i32::from(resident.collision_half_width)
    }) {
        resident.desired_heading =
            i16::try_from(heading_for_positions(nearby.position, resident.position))
                .expect("Archer separation heading is 11-bit");
    }
}

pub(super) fn step_archer_roam<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    _player: &FlightState,
    actor_views: &[Level1Actor],
    source_views: &[SourceEntityView],
    targeting_lists: &TargetingSourceLists,
) {
    move_archer(actor, world);
    if actor.phase % ARCHER_DECISION_CADENCE != 0 {
        return;
    }

    actor.entity_rng = next_rng16(actor.entity_rng);
    let direction_selector = actor.entity_rng;
    actor.entity_rng = next_rng16(actor.entity_rng);
    let sign = if direction_selector % 157 < 79 { -1 } else { 1 };
    let delta =
        i16::try_from((actor.entity_rng & 0x00ff) + 85).expect("Archer wander delta fits i16");
    actor.desired_heading = actor.desired_heading.wrapping_add(sign * delta) & 0x07ff;

    if actor.phase % ARCHER_ACQUISITION_CADENCE != 0 {
        return;
    }

    let range_squared = ARCHER_RANGE.pow(2);
    let mut player_target = None;
    let mut player_distance = u32::MAX;
    for source_entity_index in targeting_lists.players() {
        let Some(candidate) = source_view(source_views, source_entity_index) else {
            continue;
        };
        let distance = squared_wrapping_xy_distance(actor.position, candidate.position);
        let heading = heading_for_positions(actor.position, candidate.position);
        if distance <= range_squared
            && candidate.control_flags & 0x20 == 0
            && angle_distance(i32::from(actor.yaw), heading) < ARCHER_VIEW_HALF_ANGLE
            && distance < player_distance
        {
            player_target = Some(candidate);
            player_distance = distance;
        }
    }
    if let Some(target) = player_target
        .filter(|candidate| matches!(candidate.model, 0 | 1))
        .filter(|candidate| candidate.max_life != 0)
    {
        actor.target_entity_index = target.source_entity_index;
        actor.action = 34;
        enter_archer_attack_pose(actor);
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
        if candidate.kind != Level1ActorKind::Archer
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
            && angle_distance(i32::from(actor.yaw), heading) < ARCHER_VIEW_HALF_ANGLE
            && distance < linked_distance
        {
            linked = Some(candidate.source_entity_index);
            linked_distance = distance;
        }
    }
    if let Some(source_entity_index) = linked {
        actor.linked_entity_index = source_entity_index;
        actor.action = 35;
    }
}

pub(super) fn step_archer_attack<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    player: &FlightState,
    projectile_id: u32,
) -> Option<ArcherArrowProjectile> {
    move_archer(actor, world);
    if actor.target_entity_index == 0 || actor.target_entity_index != player.entity_index {
        leave_archer_attack_pose(actor);
        return None;
    }

    if actor.phase & 3 == 0 {
        actor.desired_heading =
            i16::try_from(heading_for_positions(actor.position, player.position))
                .expect("Archer heading is 11-bit");
    }
    if actor.phase % ARCHER_DECISION_CADENCE != 0 {
        return None;
    }
    if distance_3d_wrapped(actor.position, player.position) >= ARCHER_RANGE {
        leave_archer_attack_pose(actor);
        return None;
    }

    let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
        actor.position,
        player.position,
    ));
    let dz = i32::from(player.position.z.wrapping_sub(actor.position.z));
    let mut position = actor.position;
    position.z = position.z.wrapping_add(actor.collision_half_height / 2);
    Some(ArcherArrowProjectile {
        id: projectile_id,
        // The mission effect allocator is deliberately separate from the
        // source pool until all Level 1 entity families share one dispatcher.
        source_entity_index: 0,
        owner_entity_index: actor.source_entity_index,
        target_entity_index: player.entity_index,
        position,
        yaw: i16::try_from(heading_for_positions(actor.position, player.position))
            .expect("Archer arrow yaw is 11-bit"),
        pitch: pitch_for_delta(
            i32::try_from(horizontal).expect("legacy XY distance fits i32"),
            dz,
        ),
        speed: ARCHER_ARROW_SPEED,
        life_ticks: ARCHER_ARROW_LIFETIME_TICKS,
        payload: ARCHER_ARROW_PAYLOAD,
        sound_initialized: false,
        active: true,
    })
}

pub(super) fn enter_archer_attack_pose(actor: &mut Level1Actor) {
    let (rng, render_parameter_index, base_tmap, logical_height) =
        archer_attack_pose(actor.entity_rng);
    actor.entity_rng = rng;
    actor.actual_speed = 0;
    actor.render_parameter_index = Some(render_parameter_index);
    actor.base_tmap = Some(base_tmap);
    actor.logical_height = Some(logical_height);
    actor.collision_vertical_offset =
        crate::native_world::creatures::archer::collision_vertical_offset(render_parameter_index);
}

pub(super) fn leave_archer_attack_pose(actor: &mut Level1Actor) {
    actor.action = ARCHER_ACTION;
    actor.actual_speed = actor.min_speed;
    actor.target_entity_index = 0;
    actor.render_parameter_index = Some(ARCHER_RENDER_INDEX);
    actor.base_tmap = Some(ARCHER_BASE_TMAP);
    actor.logical_height = Some(ARCHER_LOGICAL_HEIGHT);
    actor.collision_vertical_offset =
        crate::native_world::creatures::archer::collision_vertical_offset(ARCHER_RENDER_INDEX);
}

pub(super) fn step_archer_linked<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    actor_views: &[Level1Actor],
) {
    if actor.linked_entity_index == 0 {
        actor.action = ARCHER_ACTION;
        return;
    }
    let Some(peer) = actor_views.iter().find(|candidate| {
        candidate.source_entity_index == actor.linked_entity_index
            && candidate.active
            && candidate.life >= 0
            && candidate.class == actor.class
            && candidate.model == actor.model
    }) else {
        actor.linked_entity_index = 0;
        actor.action = ARCHER_ACTION;
        return;
    };

    move_archer(actor, world);
    if actor.phase % ARCHER_DECISION_CADENCE != 0 {
        return;
    }

    match peer.action.wrapping_sub(32) {
        0 | 1 => {}
        2 => {
            actor.target_entity_index = peer.target_entity_index;
            actor.linked_entity_index = 0;
            actor.action = 34;
            enter_archer_attack_pose(actor);
            return;
        }
        3 => {
            actor.linked_entity_index = peer.linked_entity_index;
        }
        6 => {
            actor.target_entity_index = peer.target_entity_index;
            actor.linked_entity_index = 0;
            actor.action = 38;
            return;
        }
        _ => {
            actor.linked_entity_index = 0;
            actor.action = ARCHER_ACTION;
            return;
        }
    }

    let Some(linked) = actor_views
        .iter()
        .find(|candidate| candidate.source_entity_index == actor.linked_entity_index)
    else {
        actor.linked_entity_index = 0;
        actor.action = ARCHER_ACTION;
        return;
    };
    actor.desired_heading = i16::try_from(heading_for_positions(actor.position, linked.position))
        .expect("Archer linked heading is 11-bit");
    if let Some(nearby) = actor_views.iter().find(|candidate| {
        candidate.kind == Level1ActorKind::Archer
            && candidate.active
            && candidate.source_entity_index != actor.source_entity_index
            && candidate.owner_id != actor.owner_id
            && i32::from(
                candidate
                    .position
                    .x
                    .wrapping_sub(actor.position.x)
                    .cast_signed(),
            )
            .abs()
                < 256
            && i32::from(
                candidate
                    .position
                    .y
                    .wrapping_sub(actor.position.y)
                    .cast_signed(),
            )
            .abs()
                < 256
    }) {
        actor.desired_heading =
            i16::try_from(heading_for_positions(nearby.position, actor.position))
                .expect("Archer separation heading is 11-bit");
    }
    actor.actual_speed = peer.actual_speed.wrapping_add(peer.max_speed);
}

impl Level1MissionState {
    pub(super) fn step_dynamic_archer<W: FlightWorld>(
        &mut self,
        world: &W,
        player: &FlightState,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) -> Vec<SettlementEffect> {
        let mut effects = Vec::new();
        match resident.action {
            // `sub_1FA70` / `sub_1BD90(base=32)`: stationary idle/hit
            // reaction and same-model partner acquisition.
            32 => self.step_dynamic_archer_idle(world, source_views, resident),
            33 => {
                self.step_dynamic_archer_roam(world, player, source_views, resident, &mut effects)
            }
            34 => self.step_dynamic_archer_attack(world, source_views, resident),
            35 => self.step_dynamic_archer_linked(world, source_views, resident),
            36 => {
                if resident.reset_counter != 0 {
                    effects.push(SettlementEffect::DisableSourceSlot {
                        source_entity_index: resident.source_entity_index,
                    });
                } else {
                    resident.action = 37;
                }
            }
            37 => {
                if resident.phase & 7 == 0 {
                    // `TransformEntityToManaSphere_36BA0(false)` advances the
                    // dying entity before either allocation; exhaustion does
                    // not roll this draw back.
                    resident.entity_rng = next_rng16(resident.entity_rng);
                    let owner_entity_index = resolved_mana_owner_entity_index(
                        &self.arena.slots,
                        resident.owner_entity_index.cast_signed(),
                    );
                    self.spawn_mana_sphere_from_death(
                        world,
                        resident.source_entity_index,
                        resident.position,
                        resident.yaw,
                        resident.entity_rng,
                        ARCHER_LIFE / 2,
                        owner_entity_index,
                    );
                    if !resident.suppress_death_burst {
                        self.spawn_death_burst_from_death(
                            resident.source_entity_index,
                            resident.position,
                        );
                    }
                    effects.push(SettlementEffect::DisableSourceSlot {
                        source_entity_index: resident.source_entity_index,
                    });
                }
            }
            // Slot 38 is a deliberate address-table hole.
            38 => {}
            // `AddScroll05_04_20140`: clear dword_0x10 before the same
            // StageVar2 dispatcher. Level 1 StageVar2 remains zero.
            39 => resident.reset_counter = 0,
            _ => {}
        }
        effects
    }

    pub(super) fn step_dynamic_archer_idle<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) {
        if let Some(attacker) = consume_dynamic_archer_mailbox(resident) {
            resident.target_entity_index = attacker;
            resident.action = if resident.life < 0 { 36 } else { 34 };
            relax_to_terrain(&mut resident.position, world, 0, -128);
            if resident.action == 34 {
                enter_dynamic_archer_attack_pose(resident);
            }
            return;
        }

        if resident.phase % ARCHER_DECISION_CADENCE == 0 {
            let range_squared = ARCHER_RANGE.pow(2);
            let mut peer = None;
            let mut peer_distance = u32::MAX;
            for source_entity_index in self.arena.targeting.class_5_model(resident.model) {
                let Some(candidate) =
                    source_view(source_views, source_entity_index).filter(|candidate| {
                        candidate.active
                            && candidate.life >= 0
                            && (candidate.class, candidate.model)
                                == (resident.class, resident.model)
                            && candidate.source_entity_index != resident.source_entity_index
                            && candidate.linked_entity_index == 0
                    })
                else {
                    continue;
                };
                let distance = squared_wrapping_xy_distance(resident.position, candidate.position);
                // `sub_1BD90` asks for the partner-to-resident heading in
                // this idle-only search, unlike action 33's forward scan.
                let heading = heading_for_positions(candidate.position, resident.position);
                if distance <= range_squared
                    && angle_distance(i32::from(resident.yaw), heading) < ARCHER_VIEW_HALF_ANGLE
                    && distance < peer_distance
                {
                    peer = Some(candidate.source_entity_index);
                    peer_distance = distance;
                }
            }
            if let Some(peer) = peer {
                resident.linked_entity_index = peer;
                resident.action = 35;
            }
        }
        relax_to_terrain(&mut resident.position, world, 0, -128);
    }

    pub(super) fn step_dynamic_archer_roam<W: FlightWorld>(
        &mut self,
        world: &W,
        _player: &FlightState,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
        effects: &mut Vec<SettlementEffect>,
    ) {
        resident.reset_counter = 0;
        if let Some(attacker) = consume_dynamic_archer_mailbox(resident) {
            if resident.life < 0 {
                resident.action = 36;
            } else {
                resident.target_entity_index = attacker;
                resident.action = 34;
                relax_to_terrain(&mut resident.position, world, 0, -128);
                enter_dynamic_archer_attack_pose(resident);
            }
            return;
        }

        move_resident_archer(resident, world);
        if resident.phase % ARCHER_DECISION_CADENCE != 0 {
            return;
        }

        if resident.target_entity_index != 0 {
            let house = source_view(source_views, resident.target_entity_index);
            if house.is_none_or(|view| {
                !view.active || (view.class, view.model) != (HOUSE_CLASS, HOUSE_MODEL)
            }) {
                resident.target_entity_index = 0;
            } else {
                let house = house.expect("checked above");
                if distance_3d_wrapped(resident.position, house.position) > 0x1000 {
                    resident.desired_heading =
                        i16::try_from(heading_for_positions(resident.position, house.position))
                            .expect("Archer house heading is 11-bit");
                } else {
                    resident.reset_counter = 1;
                    resident.action = 36;
                    effects.push(SettlementEffect::TryEnterResident {
                        resident_source_entity_index: resident.source_entity_index,
                        house_source_entity_index: house.source_entity_index,
                    });
                }
                return;
            }
        }

        resident.entity_rng = next_rng16(resident.entity_rng);
        let direction_selector = resident.entity_rng;
        resident.entity_rng = next_rng16(resident.entity_rng);
        let sign = if direction_selector % 157 < 79 { -1 } else { 1 };
        let delta = i16::try_from((resident.entity_rng & 0x00ff) + 85)
            .expect("Archer wander delta fits i16");
        resident.desired_heading = resident.desired_heading.wrapping_add(sign * delta) & 0x07ff;

        if resident.phase % ARCHER_ACQUISITION_CADENCE != 0 {
            return;
        }

        let range_squared = ARCHER_RANGE.pow(2);
        let mut player_target = None;
        let mut player_distance = u32::MAX;
        for source_entity_index in self.arena.targeting.players() {
            let Some(candidate) = source_view(source_views, source_entity_index)
                .filter(|candidate| candidate.active && candidate.control_flags & 0x20 == 0)
            else {
                continue;
            };
            let distance = squared_wrapping_xy_distance(resident.position, candidate.position);
            let heading = heading_for_positions(resident.position, candidate.position);
            if distance <= range_squared
                && angle_distance(i32::from(resident.yaw), heading) < ARCHER_VIEW_HALF_ANGLE
                && distance < player_distance
            {
                player_target = Some(candidate);
                player_distance = distance;
            }
        }
        // The source validates the selected player after the nearest scan and
        // does not reconsider a farther player if the winner is ineligible.
        let mut target = player_target
            .filter(|candidate| matches!(candidate.model, 0 | 1))
            .filter(|candidate| candidate.max_life != 0);

        if target.is_none() {
            let mut building_distance = u32::MAX;
            for source_entity_index in self.arena.targeting.class_5_model(9) {
                let Some(candidate) = source_view(source_views, source_entity_index)
                    .filter(|candidate| candidate.active)
                else {
                    continue;
                };
                let distance = squared_wrapping_xy_distance(resident.position, candidate.position);
                if distance <= range_squared && distance < building_distance {
                    target = Some(candidate);
                    building_distance = distance;
                }
            }
        }
        if let Some(target) = target {
            if (target.class, target.model) == (HOUSE_CLASS, HOUSE_MODEL) {
                return;
            }
            resident.target_entity_index = target.source_entity_index;
            resident.action = 34;
            enter_dynamic_archer_attack_pose(resident);
            return;
        }

        let mut peer = None;
        let mut peer_distance = u32::MAX;
        for source_entity_index in self.arena.targeting.class_5_model(resident.model) {
            let Some(candidate) =
                source_view(source_views, source_entity_index).filter(|candidate| {
                    candidate.active
                        && candidate.life >= 0
                        && (candidate.class, candidate.model) == (resident.class, resident.model)
                        && candidate.source_entity_index != resident.source_entity_index
                        && candidate.linked_entity_index == 0
                })
            else {
                continue;
            };
            let distance = squared_wrapping_xy_distance(resident.position, candidate.position);
            let heading = heading_for_positions(resident.position, candidate.position);
            if distance <= range_squared
                && angle_distance(i32::from(resident.yaw), heading) < ARCHER_VIEW_HALF_ANGLE
                && distance < peer_distance
            {
                peer = Some(candidate.source_entity_index);
                peer_distance = distance;
            }
        }
        if let Some(peer) = peer {
            resident.linked_entity_index = peer;
            resident.action = 35;
        }
    }

    pub(super) fn step_dynamic_archer_attack<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) {
        if let Some(attacker) = consume_dynamic_archer_mailbox(resident) {
            if resident.life < 0 {
                resident.action = 36;
                restore_dynamic_archer_idle_pose(resident);
            } else {
                resident.target_entity_index = attacker;
                relax_to_terrain(&mut resident.position, world, 0, -128);
            }
            return;
        }

        move_resident_archer(resident, world);
        let Some(target) =
            source_view(source_views, resident.target_entity_index).filter(|target| {
                target.active
                    && target.life >= 0
                    && target.control_flags & SOURCE_DISABLED_FLAG == 0
            })
        else {
            leave_dynamic_archer_attack_pose(resident);
            return;
        };

        if resident.phase & 3 == 0 {
            resident.desired_heading =
                i16::try_from(heading_for_positions(resident.position, target.position))
                    .expect("Archer target heading is 11-bit");
            apply_dynamic_archer_separation(resident, source_views);
        }
        if resident.phase % ARCHER_DECISION_CADENCE != 0 {
            return;
        }
        if distance_3d_wrapped(resident.position, target.position) >= ARCHER_RANGE {
            leave_dynamic_archer_attack_pose(resident);
            return;
        }

        if target.authority == SourceEntityAuthority::Player
            && target.class == 3
            && target.model == 0
        {
            // The action-34 wrapper writes word_0x248=200 on cadence even
            // when the arrow allocator is exhausted. `sub_5EF70`'s separate
            // word_0x24=100 write remains conditional on allocation.
            self.player_archer_target_ticks = 200;
        }
        let projectile_id = self.next_effect_id;
        let Some(source_entity_index) = self
            .arena
            .allocate_event(
                SourceOccupant::ArcherArrow(projectile_id),
                self.global_rng,
                &mut self.death_bursts,
                &mut self.ambient_entities,
            )
            .map(|allocation| allocation.slot)
        else {
            return;
        };
        bind_dynamic_source_record(
            &mut self.arena.slots,
            source_entity_index,
            SourceOccupant::ArcherArrow(projectile_id),
            self.global_rng,
        );
        self.next_effect_id = self.next_effect_id.wrapping_add(1).max(1);
        let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
            resident.position,
            target.position,
        ));
        let mut position = resident.position;
        position.z = position.z.wrapping_add(resident.collision_half_height / 2);
        self.projectiles
            .push(Level1Projectile::ArcherArrow(ArcherArrowProjectile {
                id: projectile_id,
                source_entity_index,
                owner_entity_index: resident.source_entity_index,
                target_entity_index: target.source_entity_index,
                position,
                yaw: i16::try_from(heading_for_positions(resident.position, target.position))
                    .expect("Archer arrow yaw is 11-bit"),
                pitch: pitch_for_delta(
                    i32::try_from(horizontal).expect("legacy XY distance fits i32"),
                    i32::from(target.position.z.wrapping_sub(resident.position.z)),
                ),
                speed: ARCHER_ARROW_SPEED,
                life_ticks: ARCHER_ARROW_LIFETIME_TICKS,
                payload: ARCHER_ARROW_PAYLOAD,
                sound_initialized: false,
                active: true,
            }));
        self.events.push(Level1MissionEvent::ArcherArrowSpawned {
            projectile_id,
            archer_authored_index: resident.source_entity_index,
        });
    }

    pub(super) fn step_dynamic_archer_linked<W: FlightWorld>(
        &mut self,
        world: &W,
        source_views: &[SourceEntityView],
        resident: &mut DynamicResidentState,
    ) {
        if resident.linked_entity_index == 0 {
            resident.action = ARCHER_ACTION;
            return;
        }
        let peer = source_view(source_views, resident.linked_entity_index);
        let peer_valid = peer.is_some_and(|peer| {
            peer.active
                && peer.life >= 0
                && peer.control_flags & SOURCE_DISABLED_FLAG == 0
                && (peer.class, peer.model) == (resident.class, resident.model)
        });

        if let Some(attacker) = consume_dynamic_archer_mailbox(resident) {
            if peer_valid {
                self.alert_archer_peer(resident.linked_entity_index, attacker);
            }
            resident.linked_entity_index = 0;
            if resident.life < 0 {
                resident.action = 36;
            } else {
                resident.target_entity_index = attacker;
                resident.action = 34;
                relax_to_terrain(&mut resident.position, world, 0, -128);
                enter_dynamic_archer_attack_pose(resident);
            }
            return;
        }

        move_resident_archer(resident, world);
        if !peer_valid {
            resident.linked_entity_index = 0;
            resident.action = ARCHER_ACTION;
            return;
        }
        if resident.phase % ARCHER_DECISION_CADENCE != 0 {
            return;
        }
        let peer = peer.expect("validated above");
        match peer.action.wrapping_sub(32) {
            0 | 1 => {}
            2 => {
                resident.target_entity_index = peer.target_entity_index;
                resident.linked_entity_index = 0;
                resident.action = 34;
                enter_dynamic_archer_attack_pose(resident);
                return;
            }
            3 => resident.linked_entity_index = peer.linked_entity_index,
            6 => {
                resident.target_entity_index = peer.target_entity_index;
                resident.linked_entity_index = 0;
                resident.action = 38;
                return;
            }
            _ => {
                resident.linked_entity_index = 0;
                resident.action = ARCHER_ACTION;
                return;
            }
        }
        let Some(linked) = source_view(source_views, resident.linked_entity_index) else {
            resident.linked_entity_index = 0;
            resident.action = ARCHER_ACTION;
            return;
        };
        resident.desired_heading =
            i16::try_from(heading_for_positions(resident.position, linked.position))
                .expect("Archer linked heading is 11-bit");
        apply_dynamic_archer_separation(resident, source_views);
        resident.actual_speed = peer.actual_speed.wrapping_add(peer.maximum_speed);
    }

    pub(super) fn alert_archer_peer(&mut self, source_entity_index: u16, attacker: u16) {
        if let Some(peer) = self.dynamic_residents[usize::from(source_entity_index)].as_mut() {
            peer.target_entity_index = attacker;
            peer.linked_entity_index = 0;
            peer.action = 34;
            return;
        }
        if let Some(peer) = self
            .actors
            .iter_mut()
            .find(|peer| peer.source_entity_index == source_entity_index)
        {
            peer.target_entity_index = attacker;
            peer.linked_entity_index = 0;
            peer.action = 34;
        }
    }
}
