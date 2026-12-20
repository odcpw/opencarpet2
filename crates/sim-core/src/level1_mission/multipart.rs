//! Opening mission multipart head and segment updates.

use crate::campaign::mc2_rules::firefly::{
    FIREFLY_FIREBALL_LIFETIME_TICKS, FIREFLY_FIREBALL_SPEED, FireflyFireballProjectile,
};
use crate::campaign::mc2_rules::multipart::{
    MULTIPART_ATTACK_ACTION, MULTIPART_DECISION_CADENCE, MULTIPART_HEAD_COLLISION_HALF_HEIGHT,
    MULTIPART_HEAD_COLLISION_HALF_WIDTH, MULTIPART_KILL_ACTION, MULTIPART_LIFE,
    MULTIPART_LINKED_ACTION, MULTIPART_MODEL, MULTIPART_RANGE, MULTIPART_ROAM_ACTION,
    MULTIPART_SEGMENT_ACTION, MULTIPART_SEGMENT_BASE_TMAP, MULTIPART_SEGMENT_COLLISION_HALF_WIDTHS,
    MULTIPART_SEGMENT_COUNT, MULTIPART_SEGMENT_HALF_HEIGHTS, MULTIPART_SEGMENT_LOGICAL_HEIGHTS,
    MULTIPART_SEGMENT_MANA, MULTIPART_SEGMENT_RENDER_MODE, MULTIPART_SEGMENT_TRAILING_DISTANCES,
    MULTIPART_VIEW_HALF_ANGLE,
};
use crate::campaign::source_record::{SOURCE_DISABLED_FLAG, resolved_mana_owner_entity_index};
use crate::combat::actors::consume_damage;
use crate::combat::collision::{distance_3d_wrapped, squared_wrapping_xy_distance};
use crate::{
    FlightState, FlightWorld, Position, angle_distance, heading_for_positions, legacy_sqrt,
    move_entity, pitch_for_delta,
};

use super::actor_motion::{
    apply_creature_wander, apply_same_model_separation, move_multipart_head,
};
use super::actors::{Level1Actor, Level1ActorKind, Level1MultipartSegment};
use super::source_pool::{SourceOccupant, bind_dynamic_source_record};
use super::{Level1MissionState, MISSION_ACTOR_CLASS, next_rng16};

pub(super) fn step_multipart_roam<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    player: &FlightState,
    actor_views: &[Level1Actor],
) {
    move_multipart_head(actor, world);
    if actor.phase % MULTIPART_DECISION_CADENCE != 0 {
        return;
    }
    apply_creature_wander(actor);
    apply_same_model_separation(
        actor,
        actor_views,
        MULTIPART_HEAD_COLLISION_HALF_WIDTH.into(),
    );

    let range_squared = MULTIPART_RANGE.pow(2);
    let player_heading = heading_for_positions(actor.position, player.position);
    if squared_wrapping_xy_distance(actor.position, player.position) <= range_squared
        && angle_distance(i32::from(actor.yaw), player_heading) < MULTIPART_VIEW_HALF_ANGLE
    {
        actor.target_entity_index = player.entity_index;
        actor.linked_entity_index = 0;
        actor.action = MULTIPART_ATTACK_ACTION;
        return;
    }

    let linked = actor_views
        .iter()
        .filter(|candidate| {
            candidate.kind == Level1ActorKind::MultipartHead
                && candidate.active
                && candidate.life >= 0
                && candidate.source_entity_index != actor.source_entity_index
                && candidate.linked_entity_index == 0
        })
        .filter_map(|candidate| {
            let distance = squared_wrapping_xy_distance(actor.position, candidate.position);
            let heading = heading_for_positions(actor.position, candidate.position);
            (distance <= range_squared
                && angle_distance(i32::from(actor.yaw), heading) < MULTIPART_VIEW_HALF_ANGLE)
                .then_some((distance, candidate.source_entity_index))
        })
        .min_by_key(|(distance, _)| *distance);
    if let Some((_, source_entity_index)) = linked {
        actor.linked_entity_index = source_entity_index;
        actor.action = MULTIPART_LINKED_ACTION;
    }
}

pub(super) fn step_multipart_attack<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    player: &FlightState,
    actor_views: &[Level1Actor],
    projectile_id: u32,
) -> Option<FireflyFireballProjectile> {
    move_multipart_head(actor, world);
    if actor.target_entity_index == 0 || actor.target_entity_index != player.entity_index {
        actor.target_entity_index = 0;
        actor.action = MULTIPART_ROAM_ACTION;
        return None;
    }
    if actor.phase & 3 == 0 {
        actor.desired_heading =
            i16::try_from(heading_for_positions(actor.position, player.position))
                .expect("multipart heading is 11-bit");
        apply_same_model_separation(
            actor,
            actor_views,
            MULTIPART_HEAD_COLLISION_HALF_WIDTH.into(),
        );
    }
    if actor.phase % MULTIPART_DECISION_CADENCE != 0 {
        return None;
    }
    if distance_3d_wrapped(actor.position, player.position) >= MULTIPART_RANGE {
        actor.target_entity_index = 0;
        actor.action = MULTIPART_ROAM_ACTION;
        return None;
    }
    Some(spawn_multipart_fireball(
        actor,
        player.position,
        projectile_id,
    ))
}

pub(super) fn spawn_multipart_fireball(
    actor: &Level1Actor,
    target: Position,
    id: u32,
) -> FireflyFireballProjectile {
    let horizontal = legacy_sqrt(squared_wrapping_xy_distance(actor.position, target));
    let yaw = i16::try_from(heading_for_positions(actor.position, target))
        .expect("multipart fireball heading is 11-bit");
    let pitch = pitch_for_delta(
        i32::try_from(horizontal).expect("multipart fireball distance fits i32"),
        i32::from(target.z.wrapping_sub(actor.position.z)),
    );
    let mut position = actor.position;
    position.z = position
        .z
        .wrapping_add(MULTIPART_HEAD_COLLISION_HALF_HEIGHT);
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
        // This is the separate multipart caller's source1CC20 default.
        payload: i32::from(crate::level_definition::WORM_PROPERTIES.projectile_damage),
        active: true,
    }
}

pub(super) fn step_multipart_linked<W: FlightWorld>(
    actor: &mut Level1Actor,
    world: &W,
    actor_views: &[Level1Actor],
) {
    move_multipart_head(actor, world);
    if actor.phase % MULTIPART_DECISION_CADENCE != 0 {
        return;
    }
    let Some(peer) = actor_views.iter().find(|candidate| {
        candidate.source_entity_index == actor.linked_entity_index
            && candidate.kind == Level1ActorKind::MultipartHead
            && candidate.active
            && candidate.life >= 0
    }) else {
        actor.linked_entity_index = 0;
        actor.action = MULTIPART_ROAM_ACTION;
        return;
    };
    match peer.action.wrapping_sub(24) {
        0 | 1 => {}
        2 => {
            actor.target_entity_index = peer.target_entity_index;
            actor.linked_entity_index = 0;
            actor.action = MULTIPART_ATTACK_ACTION;
            return;
        }
        3 => actor.linked_entity_index = peer.linked_entity_index,
        _ => {
            actor.linked_entity_index = 0;
            actor.action = MULTIPART_ROAM_ACTION;
            return;
        }
    }
    if let Some(linked) = actor_views
        .iter()
        .find(|candidate| candidate.source_entity_index == actor.linked_entity_index)
    {
        actor.desired_heading =
            i16::try_from(heading_for_positions(actor.position, linked.position))
                .expect("multipart linked heading is 11-bit");
    }
    apply_same_model_separation(
        actor,
        actor_views,
        MULTIPART_HEAD_COLLISION_HALF_WIDTH.into(),
    );
    actor.actual_speed = peer.actual_speed.wrapping_add(peer.max_speed);
}

impl Level1MissionState {
    pub(super) fn step_multipart_segment_slot<W: FlightWorld>(
        &mut self,
        world: &W,
        source_slot: u16,
    ) {
        let Some(index) = self
            .multipart_segments
            .iter()
            .position(|segment| segment.source_entity_index == source_slot)
        else {
            return;
        };
        let segment = self.multipart_segments[index];
        if !segment.active {
            return;
        }

        if segment.action == MULTIPART_KILL_ACTION {
            if segment.phase & 7 == 0 {
                let mut dead = segment;
                dead.active = false;
                dead.visible = false;
                dead.phase = dead.phase.wrapping_add(1);
                self.multipart_segments[index] = dead;
                let rng = next_rng16(source_slot.wrapping_add(self.global_rng as u16));
                let owner_entity_index =
                    resolved_mana_owner_entity_index(&self.arena.slots, dead.owner_id);
                self.spawn_mana_sphere_from_death(
                    world,
                    source_slot,
                    dead.position,
                    dead.yaw,
                    rng,
                    MULTIPART_SEGMENT_MANA,
                    owner_entity_index,
                );
                self.spawn_death_burst_from_death(source_slot, dead.position);
                self.arena.pool.disable_slot(source_slot);
                self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
            } else {
                self.multipart_segments[index].phase =
                    self.multipart_segments[index].phase.wrapping_add(1);
            }
            return;
        }
        if segment.action != MULTIPART_SEGMENT_ACTION {
            return;
        }

        let predecessor = self
            .actors
            .iter()
            .find(|actor| {
                actor.source_entity_index == segment.predecessor_source_entity_index
                    && actor.class == MISSION_ACTOR_CLASS
                    && actor.active
            })
            .map(|actor| (actor.position, actor.class))
            .or_else(|| {
                self.multipart_segments
                    .iter()
                    .find(|candidate| {
                        candidate.source_entity_index == segment.predecessor_source_entity_index
                            && candidate.class == MISSION_ACTOR_CLASS
                            && candidate.active
                    })
                    .map(|candidate| (candidate.position, candidate.class))
            });
        let Some((predecessor_position, predecessor_class)) = predecessor else {
            self.multipart_segments[index].active = false;
            self.multipart_segments[index].visible = false;
            self.arena.pool.disable_slot(source_slot);
            self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
            return;
        };
        if predecessor_class != MISSION_ACTOR_CLASS {
            self.multipart_segments[index].active = false;
            self.multipart_segments[index].visible = false;
            self.arena.pool.disable_slot(source_slot);
            self.arena.slots[usize::from(source_slot)].control_flags |= SOURCE_DISABLED_FLAG;
            return;
        }

        let current_position = self.multipart_segments[index].position;
        let yaw = i16::try_from(heading_for_positions(
            current_position,
            predecessor_position,
        ))
        .expect("multipart segment heading is 11-bit");
        let horizontal = legacy_sqrt(squared_wrapping_xy_distance(
            current_position,
            predecessor_position,
        ));
        let pitch = pitch_for_delta(
            i32::try_from(horizontal).expect("multipart segment distance fits i32"),
            i32::from(predecessor_position.z.wrapping_sub(current_position.z)),
        );
        let mut trailing_position = predecessor_position;
        move_entity(
            &mut trailing_position,
            yaw,
            pitch,
            -self.multipart_segments[index].trailing_distance,
        );
        let body = &mut self.multipart_segments[index];
        body.yaw = yaw;
        body.pitch = pitch;
        body.position = trailing_position;
        let relations = &mut self.arena.house_links[usize::from(source_slot)];
        consume_damage(
            &mut body.life,
            &mut body.pending_damage,
            &mut body.pending_attacker,
            &mut relations[1],
        );
        if body.life < 0 {
            relations[0] = relations[1];
        }
        body.phase = body.phase.wrapping_add(1);
    }

    pub(super) fn construct_multipart_segments(
        &mut self,
        head_authored_index: u16,
        head_source_entity_index: u16,
    ) {
        let Some(head) = self
            .actors
            .iter()
            .find(|actor| {
                actor.authored_index == head_authored_index
                    && actor.source_entity_index == head_source_entity_index
                    && actor.active
            })
            .copied()
        else {
            return;
        };
        let mut predecessor_source_entity_index = head_source_entity_index;
        for ordinal in 0..MULTIPART_SEGMENT_COUNT {
            let Some(source_entity_index) = self
                .arena
                .allocate_event(
                    SourceOccupant::MultipartSegment(0),
                    self.global_rng,
                    &mut self.death_bursts,
                    &mut self.ambient_entities,
                )
                .map(|allocation| allocation.slot)
            else {
                break;
            };
            let occupant = SourceOccupant::MultipartSegment(source_entity_index);
            self.arena
                .pool
                .replace_occupant(source_entity_index, occupant);
            bind_dynamic_source_record(
                &mut self.arena.slots,
                source_entity_index,
                occupant,
                self.global_rng,
            );
            let record = &mut self.arena.slots[usize::from(source_entity_index)];
            // `qmemcpy` copies the head seed and family ID after the allocator
            // initialized the child slot, then the constructor overwrites the
            // animation ordinal and action.
            record.entity_rng = head.entity_rng;
            record.phase = u8::try_from(ordinal).expect("multipart ordinal fits u8");
            record.action = MULTIPART_SEGMENT_ACTION;

            let segment = Level1MultipartSegment {
                source_entity_index,
                head_authored_index,
                head_source_entity_index,
                predecessor_source_entity_index,
                successor_source_entity_index: 0,
                ordinal: u8::try_from(ordinal).expect("multipart ordinal fits u8"),
                class: MISSION_ACTOR_CLASS,
                model: MULTIPART_MODEL,
                action: MULTIPART_SEGMENT_ACTION,
                owner_id: head_source_entity_index.cast_signed(),
                position: head.position,
                life: MULTIPART_LIFE,
                pending_damage: 0,
                pending_attacker: 0,
                yaw: head.yaw,
                pitch: head.yaw,
                phase: u8::try_from(ordinal).expect("multipart ordinal fits u8"),
                trailing_distance: MULTIPART_SEGMENT_TRAILING_DISTANCES[ordinal],
                collision_half_width: MULTIPART_SEGMENT_COLLISION_HALF_WIDTHS[ordinal],
                collision_half_height: MULTIPART_SEGMENT_HALF_HEIGHTS[ordinal],
                render_parameter_index: 89
                    + u16::try_from(ordinal).expect("multipart ordinal fits u16"),
                base_tmap: MULTIPART_SEGMENT_BASE_TMAP,
                render_mode: MULTIPART_SEGMENT_RENDER_MODE,
                logical_height: MULTIPART_SEGMENT_LOGICAL_HEIGHTS[ordinal],
                active: true,
                visible: true,
            };
            if predecessor_source_entity_index == head_source_entity_index {
                if let Some(head) = self
                    .actors
                    .iter_mut()
                    .find(|actor| actor.authored_index == head_authored_index)
                {
                    head.multipart_first_segment_index = source_entity_index;
                }
            } else if let Some(predecessor) = self
                .multipart_segments
                .iter_mut()
                .find(|segment| segment.source_entity_index == predecessor_source_entity_index)
            {
                predecessor.successor_source_entity_index = source_entity_index;
            }
            self.multipart_segments.push(segment);
            predecessor_source_entity_index = source_entity_index;
        }
    }
}
