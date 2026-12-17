//! Source Firefly construction shared by the MC2 arena and package sessions.
use super::*;

/// Build exactly the source rows after the caller has allocated a generation.
pub(crate) fn construct(
    source_entity_index: u16,
    authored_index: Option<u16>,
    position: Position,
    route: Option<FireflyStageRoute>,
    max_life: i32,
    initial_rng: u16,
    source_byte_3e: u8,
) -> (
    ImportedCreature,
    ImportedCreatureRuntime,
    AuthoredFireflyRuntime,
) {
    let entity_rng = next_rng16(initial_rng);
    let heading = i16::try_from(entity_rng & 0x07ff)
        .expect("Firefly heading fits i16")
        .wrapping_sub(1);
    let source = ImportedCreature {
        source_entity_index,
        entity_rng,
        authored_index: authored_index.unwrap_or(IMPORTED_FIREFLY_AUTHORED_INDEX),
        model: FIREFLY_MODEL,
        action: if route.is_some() {
            FIREFLY_STAGE_ACTION
        } else {
            FIREFLY_ROAM_ACTION
        },
        minimum_speed: FIREFLY_CLASS_PROPERTIES.minimum_speed,
        maximum_speed: FIREFLY_CLASS_PROPERTIES.maximum_speed,
        actual_speed: FIREFLY_CLASS_PROPERTIES.minimum_speed,
        max_life,
        life: max_life,
        mana: (FIREFLY_CLASS_PROPERTIES.max_life >> 1),
        max_mana: 0,
        subspell_index: FIREFLY_CLASS_PROPERTIES.contact_damage,
        dword_0x10: i32::from(source_entity_index % 100),
        pending_word_0x62: 0,
        word_0x26: 0,
        word_0x24: 0,
        byte_0x3b: 0,
        word_0x96_150: 0,
        byte_0x46_70: 0,
        particle_index: MC2_FIREFLY_ASSETS.particle,
        source_byte_3e,
        source_byte_39: FIREFLY_CLASS_PROPERTIES
            .scan_period
            .wrapping_sub(source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period)
            .wrapping_add(4),
        yaw: heading,
        pitch: heading,
        roll: heading,
        fov: 0,
        shift_rot_x: MC2_FIREFLY_ASSETS.shift_x,
        shift_rot_y: MC2_FIREFLY_ASSETS.shift_y,
        position,
        phase: 0,
        drawing_enabled: true,
        active: true,
    };
    let runtime = ImportedCreatureRuntime {
        source_entity_index,
        byte_0x38: 1,
        xtype: 3,
        descriptor_index: MC2_FIREFLY_ASSETS.descriptor,
        pending_damage: 0,
        linked_head: 0,
    };
    let firefly = AuthoredFireflyRuntime {
        source_entity_index,
        entity_id: source_entity_index,
        authored_index,
        linked_entity_index: 0,
        control_flags: 8,
        byte_0x38: 1,
        xtype: 3,
        descriptor_index: MC2_FIREFLY_ASSETS.descriptor,
        stage_var1: route.map_or(0, |route| route.stage_var1),
        stage_var2: route.map_or(0, |route| route.stage_var2),
        stage_target: route.map_or(Position::default(), |route| route.target),
        movement_blocked: false,
        parent_entity_index: 0,
        parent_generation: 0,
        word_0x2e: 0,
        alliance_duration: 0,
        stage_relation: route
            .filter(|route| route.stage_var2 == 6)
            .map_or(0, |route| route.target.x),
    };
    (source, runtime, firefly)
}

/// Run the source charge callback against the caller's current target view.
pub(crate) fn charge(
    source: &mut ImportedCreature,
    state: &AuthoredFireflyRuntime,
    target: Option<FireflyAttackTarget>,
    mut separate: impl FnMut(&mut ImportedCreature) -> Result<(), String>,
) -> Result<FireflyAttackStep, String> {
    let Some(target) = target.filter(|target| {
        target.live && target.entity_index != 0 && target.entity_index == source.word_0x96_150
    }) else {
        // Source LABEL_92 resets only action and speed. The target word,
        // attack substate, and Firefly peer word are deliberately left
        // untouched here.
        source.action = FIREFLY_ROAM_ACTION;
        source.actual_speed = source.minimum_speed;
        return Ok(FireflyAttackStep {
            live: true,
            ..FireflyAttackStep::default()
        });
    };

    let mut sound_id = None;
    let mut contact = None;
    let mut fireball = None;
    loop {
        match source.byte_0x46_70 {
            0 => {
                source.actual_speed = source.minimum_speed;
                source.byte_0x46_70 = 1;
            }
            1 => {
                source.entity_rng = next_rng16(source.entity_rng);
                let orbit_yaw = target.yaw.wrapping_sub(256).wrapping_add(
                    i16::try_from((u32::from(source.entity_rng % 90) << 11) / 360)
                        .expect("Firefly orbit delta fits i16"),
                ) & 0x07ff;
                let mut orbit_point = target.position;
                crate::move_entity(&mut orbit_point, orbit_yaw, 0, FIREFLY_ORBIT_RADIUS);
                if firefly_distance_3d(source.position, orbit_point)
                    <= FIREFLY_ORBIT_REACHED_DISTANCE
                {
                    source.byte_0x46_70 = 2;
                } else {
                    source.roll =
                        i16::try_from(crate::heading_for_positions(source.position, orbit_point))
                            .expect("Firefly orbit heading fits i16");
                    if source.source_byte_3e & 3 == 0 {
                        separate(source)?;
                    }
                }
                break;
            }
            2 => {
                source.actual_speed = source.maximum_speed;
                source.entity_rng = next_rng16(source.entity_rng);
                source.dword_0x10 =
                    i32::from(target.position.z) + i32::from(source.entity_rng & 0x03ff);
                source.byte_0x46_70 = 3;
            }
            3 => {
                source.roll = i16::try_from(crate::heading_for_positions(
                    source.position,
                    target.position,
                ))
                .expect("Firefly target heading fits i16");
                if source.source_byte_3e & 3 != 0 {
                    break;
                }
                separate(source)?;
                let mut ahead = target.position;
                crate::move_entity(&mut ahead, target.yaw, 0, FIREFLY_ORBIT_RADIUS);
                if firefly_distance_3d(source.position, ahead) > FIREFLY_ORBIT_REACHED_DISTANCE {
                    source.byte_0x46_70 = 0;
                    break;
                }
                source.entity_rng = next_rng16(source.entity_rng);
                let maneuver = source.entity_rng % 287;
                if maneuver & 0x3f == 0 {
                    source.byte_0x46_70 = 6;
                }
                if maneuver & 0x1f == 0 {
                    source.byte_0x46_70 = 7;
                }
                if maneuver == 0 {
                    source.byte_0x46_70 = 4;
                }
                if maneuver & 3 == 0 {
                    source.position.z = source.position.z.wrapping_add(
                        if i32::from(source.position.z) <= source.dword_0x10 {
                            64
                        } else {
                            -64
                        },
                    );
                }
                break;
            }
            4 => {
                source.actual_speed = source.minimum_speed;
                source.byte_0x46_70 = 5;
            }
            5 => {
                if source.source_byte_3e & 3 == 0 {
                    source.roll = i16::try_from(crate::heading_for_positions(
                        source.position,
                        target.position,
                    ))
                    .expect("Firefly firing heading fits i16");
                    separate(source)?;
                }
                if source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period == 0 {
                    if firefly_distance_3d(source.position, target.position)
                        >= u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
                    {
                        source.byte_0x46_70 = 6;
                    } else {
                        let angle_origin = source.position;
                        let horizontal = crate::legacy_sqrt(squared_wrapping_xy_distance(
                            angle_origin,
                            target.position,
                        ));
                        let yaw = i16::try_from(crate::heading_for_positions(
                            angle_origin,
                            target.position,
                        ))
                        .expect("Firefly fireball heading fits i16");
                        let pitch = crate::pitch_for_delta(
                            i32::try_from(horizontal).expect("Firefly target distance fits i32"),
                            i32::from(target.position.z.wrapping_sub(angle_origin.z)),
                        );
                        let mut position = angle_origin;
                        position.z = position.z.wrapping_add(source.shift_rot_y);
                        fireball = Some(FireflyFireballLaunch {
                            owner_entity_index: state.entity_id,
                            target_entity_index: target.entity_index,
                            target_class: target.class,
                            target_model: target.model,
                            constructor_position: angle_origin,
                            position,
                            target_position: target.position,
                            yaw,
                            pitch,
                            payload: FIREFLY_CLASS_PROPERTIES.ranged_damage,
                        });
                    }
                }
                break;
            }
            6 => {
                source.action = FIREFLY_ROAM_ACTION;
                source.actual_speed = source.minimum_speed;
                break;
            }
            7 => {
                source.actual_speed = source.minimum_speed.wrapping_mul(3);
                source.entity_rng = next_rng16(source.entity_rng);
                sound_id = Some(MC2_FIREFLY_ASSETS.charge_sound_base + (source.entity_rng & 1));
                source.dword_0x10 = FIREFLY_CHARGE_DURATION;
                source.byte_0x46_70 = 8;
            }
            8 | 9 => {
                source.dword_0x10 = source.dword_0x10.wrapping_sub(1);
                if source.dword_0x10 == 0 {
                    source.byte_0x46_70 = 0;
                    break;
                }
                if source.source_byte_3e & 3 == 0 {
                    if source.dword_0x10 > 16 {
                        source.roll = i16::try_from(crate::heading_for_positions(
                            source.position,
                            target.position,
                        ))
                        .expect("Firefly charge heading fits i16");
                    }
                    separate(source)?;
                }
                let altitude_delta = i32::from(target.position.z)
                    .wrapping_sub(i32::from(source.position.z))
                    .clamp(-64, 64);
                source.position.z = source.position.z.wrapping_add(
                    i16::try_from(altitude_delta).expect("clamped Firefly altitude delta fits i16"),
                );
                if source.byte_0x46_70 == 8
                    && firefly_distance_3d(source.position, target.position)
                        < FIREFLY_CHARGE_CONTACT_RANGE
                {
                    contact = Some(FireflyContact {
                        target_entity_index: target.entity_index,
                        attacker_entity_index: state.entity_id,
                        damage: i32::from(source.subspell_index),
                    });
                    source.byte_0x46_70 = 9;
                }
                if source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period == 0
                    && firefly_distance_3d(source.position, target.position)
                        >= u32::from(FIREFLY_CLASS_PROPERTIES.target_range)
                {
                    source.byte_0x46_70 = 6;
                }
                break;
            }
            // HitFirebug_25610's default returns after the callback's
            // movement and target prelude without another attack action.
            _ => break,
        }
    }

    Ok(FireflyAttackStep {
        live: true,
        sound_id,
        contact,
        fireball,
    })
}

/// Consume the source damage mailbox and death actions using the caller's world view.
pub(crate) fn lifecycle<W: FlightWorld>(
    source: &mut ImportedCreature,
    runtime: &ImportedCreatureRuntime,
    firefly: &mut AuthoredFireflyRuntime,
    terrain: &W,
    observation: Option<FireflyDamageObservation>,
    attacker_is_firefly: impl Fn(u16) -> bool,
    events: &mut Vec<EconomyEvent>,
) -> Result<FireflyLifecycleStep, String> {
    let source_slot = source.source_entity_index;
    // sub_1C560 returns to base+1 before touching damage when its
    // linked address is zero. The linked callback owns that transition.
    if source.action == FIREFLY_LINKED_ACTION && firefly.linked_entity_index == 0 {
        return Ok(FireflyLifecycleStep::default());
    }

    // Parent-bound stage actions own their distinct damage/expiry order;
    // mode 17 does not consume the mailbox at all.
    if source.action == FIREFLY_STAGE_ACTION && !matches!(firefly.stage_var2, 1..=9) {
        return Ok(FireflyLifecycleStep::default());
    }

    if observation.is_some()
        && source.pending_word_0x62 == 0
        && observation.is_none_or(|value| value.child.is_none())
    {
        source.word_0x26 = 0;
    }

    if (source.pending_word_0x62 != 0
        || observation.is_some_and(|value| value.child.is_some())
        || (source.action == FIREFLY_LINKED_ACTION && source.life < 0))
        && !matches!(source.action, FIREFLY_PRE_KILL_ACTION | FIREFLY_KILL_ACTION)
    {
        let prior_action = source.action;
        let guard_hit = prior_action == FIREFLY_STAGE_ACTION && firefly.stage_var2 == 2;
        let stage_hit = prior_action == FIREFLY_STAGE_ACTION && matches!(firefly.stage_var2, 1..=9);
        let mut post_stage_scan = (prior_action == FIREFLY_STAGE_ACTION
            && matches!(firefly.stage_var2, 3 | 4))
        .then_some(firefly.stage_var2);
        let direct_attacker = source.pending_word_0x62;
        let damage = runtime.pending_damage;
        if direct_attacker != 0 {
            source.life = source.life.wrapping_sub(damage);
        }
        let (life, attacker) = observation
            .and_then(|value| value.child)
            .unwrap_or((source.life, direct_attacker));
        source.life = life;
        source.word_0x26 = attacker;
        source.pending_word_0x62 = 0;
        // The source consumers clear only word62, retaining dword5E.
        // A following ownerless11900 contact adds this residue, while
        // an ordinary10C80 write replaces it.
        let lethal = source.life < 0;
        let same_family = stage_hit
            && observation.map_or_else(
                || attacker_is_firefly(attacker),
                |value| value.attacker_is_firefly,
            );
        if lethal {
            source.word_0x24 = attacker;
            firefly.linked_entity_index = 0;
            source.action = FIREFLY_PRE_KILL_ACTION;
        } else if !same_family {
            source.word_0x96_150 = attacker;
            if stage_hit {
                firefly.stage_var2 = 10;
            }
            firefly.linked_entity_index = 0;
            source.action = FIREFLY_ATTACK_ACTION;
            source.byte_0x46_70 = if prior_action == FIREFLY_ATTACK_ACTION {
                7
            } else {
                0
            };
        } else if guard_hit {
            // sub_1DBF0 still scans after a same-family hit, but its
            // sub_1DDA0/sub_1E1C0 mailbox branch does not move first.
            post_stage_scan = Some(2);
        }
        if !lethal
            && (stage_hit || matches!(prior_action, FIREFLY_ROAM_ACTION | FIREFLY_LINKED_ACTION))
        {
            crate::ground_creature_motion::relax_to_terrain(
                &mut source.position,
                terrain,
                FIREFLY_CLASS_PROPERTIES.ground_clearance,
                FIREFLY_CLASS_PROPERTIES.descent,
            );
        }
        if direct_attacker != 0 {
            events.push(EconomyEvent::DamageApplied {
                target_entity_index: source_slot,
                attacker_entity_index: direct_attacker,
                damage,
                lethal,
            });
        }
        return Ok(FireflyLifecycleStep {
            handled: true,
            retained_for_epilogue: true,
            pre_kill_credit: None,
            post_stage_scan,
            death_due: false,
        });
    }

    if source.life < 0 && !matches!(source.action, FIREFLY_PRE_KILL_ACTION | FIREFLY_KILL_ACTION) {
        // Stage action159 also consumes terrain-written negative life.
        // With no new mailbox, sub_1DDA0/sub_1E1C0 clears the attacker.
        source.word_0x26 = 0;
        source.word_0x24 = 0;
        let post_stage_scan = (source.action == FIREFLY_STAGE_ACTION
            && matches!(firefly.stage_var2, 3 | 4))
        .then_some(firefly.stage_var2);
        source.action = FIREFLY_PRE_KILL_ACTION;
        return Ok(FireflyLifecycleStep {
            handled: true,
            retained_for_epilogue: true,
            pre_kill_credit: None,
            post_stage_scan,
            death_due: false,
        });
    }
    if source.action == FIREFLY_PRE_KILL_ACTION {
        let pre_kill_credit = (source.word_0x24 != 0).then_some(source.word_0x24);
        source.action = FIREFLY_KILL_ACTION;
        return Ok(FireflyLifecycleStep {
            handled: true,
            retained_for_epilogue: true,
            pre_kill_credit,
            post_stage_scan: None,
            death_due: false,
        });
    }
    if source.action != FIREFLY_KILL_ACTION {
        return Ok(FireflyLifecycleStep::default());
    }
    Ok(FireflyLifecycleStep {
        handled: true,
        retained_for_epilogue: true,
        pre_kill_credit: None,
        post_stage_scan: None,
        death_due: source.source_byte_3e & 7 == 0,
    })
}

pub(crate) fn motion<W: FlightWorld>(
    source: &mut ImportedCreature,
    state: &mut AuthoredFireflyRuntime,
    terrain: &W,
) -> bool {
    // sub_1B8C0 consumes byte1 bit3 before any terrain probe or motion.
    if state.control_flags & 0x800 != 0 {
        state.control_flags &= !0x800;
        return false;
    }
    let transition = crate::ground_creature_motion::step_ground_creature_motion(
        source.position,
        source.yaw,
        source.roll,
        source.actual_speed,
        terrain,
        crate::ground_creature_motion::GroundCreatureMotionConfig {
            half_width: source.shift_rot_x,
            half_height: source.shift_rot_y,
            ground_clearance: FIREFLY_CLASS_PROPERTIES.ground_clearance,
            descent: FIREFLY_CLASS_PROPERTIES.descent,
            turn_limit: FIREFLY_CLASS_PROPERTIES.turn_limit,
            terrain_mask: FIREFLY_CLASS_PROPERTIES.terrain_mask,
            maximum_tile_slope: FIREFLY_CLASS_PROPERTIES.maximum_slope,
        },
    );
    source.position = transition.position;
    source.yaw = transition.yaw;
    state.movement_blocked = transition.movement_blocked;
    if transition.killed {
        source.life = -1;
    }
    // Descriptor88 has byte32 bit0: a fatal four-candidate blockage also
    // decrements source364D2, independently of the later death callback.
    transition.killed
}

pub(crate) fn wander(source: &mut ImportedCreature) {
    source.entity_rng = next_rng16(source.entity_rng);
    let direction = source.entity_rng;
    source.entity_rng = next_rng16(source.entity_rng);
    let sign = if direction % 157 < 79 { -1 } else { 1 };
    let delta =
        i16::try_from((source.entity_rng & 0x00ff) + 85).expect("Firefly wander delta fits i16");
    source.roll = source.roll.wrapping_add(sign * delta) & 0x07ff;
}

/// Source action-153 scan after the caller's ordinary movement prelude.
pub(crate) fn roam_scan(
    source: &mut ImportedCreature,
    state: &mut AuthoredFireflyRuntime,
    mut target: impl FnMut(&ImportedCreature) -> Result<Option<u16>, String>,
    mut peer: impl FnMut(&ImportedCreature) -> Result<Option<u16>, String>,
) -> Result<(), String> {
    if source.source_byte_3e % FIREFLY_CLASS_PROPERTIES.scan_period == 0 {
        wander(source);
        if source.source_byte_39 != 0 {
            if let Some(slot) = target(source)? {
                source.word_0x96_150 = slot;
                source.byte_0x46_70 = 0;
                source.action = FIREFLY_ATTACK_ACTION;
            } else if let Some(slot) = peer(source)? {
                state.linked_entity_index = slot;
                source.action = FIREFLY_LINKED_ACTION;
            }
        }
    }
    Ok(())
}

/// Exact class-3 scan predicate; the caller retains source-list tie order.
pub(crate) fn class3_distance(
    source: &ImportedCreature,
    position: Position,
    control_flags: u32,
    wrap_x: bool,
) -> Option<u32> {
    if control_flags & 0x20 != 0 {
        return None;
    }
    let dx = if wrap_x {
        i32::from(position.x.wrapping_sub(source.position.x).cast_signed())
    } else {
        i32::from(position.x) - i32::from(source.position.x)
    };
    let dy = i32::from(position.y.wrapping_sub(source.position.y).cast_signed());
    let distance = dx
        .wrapping_mul(dx)
        .wrapping_add(dy.wrapping_mul(dy))
        .cast_unsigned();
    let heading = crate::heading_for_positions(source.position, position);
    (distance <= u32::from(FIREFLY_CLASS_PROPERTIES.target_range).pow(2)
        && crate::angle_distance(i32::from(source.yaw), heading)
            < FIREFLY_CLASS_PROPERTIES.target_half_angle)
        .then_some(distance)
}

/// Exact model-19 peer predicate; caller enforces live relation and tie order.
pub(crate) fn peer_distance(
    source: &ImportedCreature,
    position: Position,
    peer_to_source: bool,
) -> Option<u32> {
    let distance = squared_wrapping_xy_distance(source.position, position);
    let heading = if peer_to_source {
        crate::heading_for_positions(position, source.position)
    } else {
        crate::heading_for_positions(source.position, position)
    };
    (distance <= u32::from(FIREFLY_CLASS_PROPERTIES.target_range).pow(2)
        && crate::angle_distance(i32::from(source.yaw), heading)
            < FIREFLY_CLASS_PROPERTIES.target_half_angle)
        .then_some(distance)
}

/// Source first-peer overlap steering; caller supplies source-list order.
pub(crate) fn separation_heading(
    source: &ImportedCreature,
    source_id: u16,
    peer_id: u16,
    position: Position,
    signed_axes: bool,
) -> Option<i16> {
    let axis = |value: u16| {
        if signed_axes {
            i32::from(value.cast_signed())
        } else {
            i32::from(value)
        }
    };
    (peer_id != source_id
        && (axis(position.x) - axis(source.position.x)).abs() < i32::from(source.shift_rot_x)
        && (axis(position.y) - axis(source.position.y)).abs() < i32::from(source.shift_rot_x))
    .then(|| {
        i16::try_from(crate::heading_for_positions(position, source.position))
            .expect("Firefly separation heading fits i16")
    })
}
