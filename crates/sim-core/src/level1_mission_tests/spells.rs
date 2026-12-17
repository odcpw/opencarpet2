fn install_spell_pickup(
    mission: &mut Level1MissionState,
    family: u8,
    action: u8,
    source_entity_index: u16,
    position: Position,
) {
    let global_rng_low =
        u16::try_from(mission.global_rng & u32::from(u16::MAX)).expect("masked source RNG");
    let mut actor = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .copied()
        .expect("Level 1 Castle jar supplies the class-15 pickup shape");
    actor.authored_index = 900 + u16::from(family);
    actor.source_entity_index = source_entity_index;
    actor.kind = if family == SPEED_SPELL_FAMILY {
        Level1ActorKind::SpeedSpellJar
    } else {
        Level1ActorKind::CastleSpellJar
    };
    actor.class = SPELL_PICKUP_CLASS;
    actor.model = family;
    actor.action = action;
    actor.position = position;
    actor.owner_id = source_entity_index.cast_signed();
    actor.phase = 0;
    actor.state_timer = 0;
    actor.state_value = 0;
    actor.active = true;
    actor.collected = false;
    actor.visible = true;
    mission.arena.pool.occupants[usize::from(source_entity_index)] =
        Some(SourceOccupant::Authored(actor.authored_index));
    mission.arena.pool.disabled[usize::from(source_entity_index)] = false;
    mission.arena.pool.replaceable[usize::from(source_entity_index)] = false;
    mission
        .arena
        .pool
        .free_stack
        .retain(|slot| *slot != source_entity_index);
    mission.arena.slots[usize::from(source_entity_index)] = SourceSlot {
        index: source_entity_index,
        active: true,
        class: SPELL_PICKUP_CLASS,
        model: family,
        action,
        phase: 0,
        entity_rng: source_entity_index.wrapping_add(global_rng_low),
        control_flags: 8,
    };
    mission.actors.push(actor);
}

fn install_spell_jar_reward_source(
    mission: &mut Level1MissionState,
    source_entity_index: u16,
    phase: u8,
    entity_rng: u16,
    position: Position,
) {
    let mut actor = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::CastleSpellJar)
        .copied()
        .expect("Level 1 Castle jar supplies a typed source position");
    actor.authored_index = 950;
    actor.source_entity_index = source_entity_index;
    actor.class = SPELL_JAR_REWARD_CLASS;
    actor.model = SPELL_JAR_REWARD_MODEL;
    actor.action = SPELL_JAR_REWARD_ACTION;
    actor.position = position;
    actor.phase = phase;
    actor.entity_rng = entity_rng;
    actor.active = true;
    actor.collected = false;
    actor.visible = false;
    mission.arena.pool.occupants[usize::from(source_entity_index)] =
        Some(SourceOccupant::Authored(actor.authored_index));
    mission.arena.pool.disabled[usize::from(source_entity_index)] = false;
    mission.arena.pool.replaceable[usize::from(source_entity_index)] = false;
    mission
        .arena
        .pool
        .free_stack
        .retain(|slot| *slot != source_entity_index);
    mission.arena.slots[usize::from(source_entity_index)] = SourceSlot {
        index: source_entity_index,
        active: true,
        class: SPELL_JAR_REWARD_CLASS,
        model: SPELL_JAR_REWARD_MODEL,
        action: SPELL_JAR_REWARD_ACTION,
        phase,
        entity_rng,
        control_flags: 8,
    };
    mission.actors.push(actor);
}

/// Isolate one already-unlocked handler profile.
///
/// The action-98 -> opcode-31 production reachability chain is exercised
/// separately in the existing experience-scroll case below.
fn configured_isolated_speed_profile_case(
    tier: i8,
    target_speed: i16,
) -> (Level1MissionState, FlightState, FlightContext) {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(30_000, 30_000);
    mission.has_speed_spell = true;
    mission.speed_tier = 2;
    let actor = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar");
    actor.active = true;
    actor.collected = true;
    actor.source_entity_index = 900;
    actor.phase = 0;
    actor.state_value = 0;
    let mut context = FlightContext {
        spell_fire: Some(crate::SpellFireContext::default()),
        ..FlightContext::default()
    };
    mission.sync_collected_spell_holders(&mut context);
    let profile = speed_spell_profile(tier);
    let holder = context
        .spell_fire
        .as_mut()
        .expect("spell context")
        .holders
        .iter_mut()
        .find(|holder| holder.entity_index == 900)
        .expect("Speed holder");
    holder.level_gate = tier;
    context
        .spell_fire
        .as_mut()
        .expect("spell context")
        .family_selected_tiers[usize::from(SPEED_SPELL_FAMILY)] = tier;
    mission.sync_collected_spell_holders(&mut context);
    let holder = context
        .spell_fire
        .as_mut()
        .expect("spell context")
        .holders
        .iter_mut()
        .find(|holder| holder.entity_index == 900)
        .expect("Speed holder");
    assert_eq!(holder.activation_value, profile.activation_ticks);
    assert_eq!(holder.mana_cost, profile.mana_cost);
    holder.active_value = profile.activation_ticks.cast_signed();
    mission.capture_spell_holder_active_values(&context);
    let mut state = FlightState {
        entity_index: 152,
        target_speed,
        actual_speed: target_speed,
        ..FlightState::default()
    };
    mission.sync_speed_holder_projection(&mut state, &mut context);
    (mission, state, context)
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the fixed PLAN-23 inventory keeps all Speed profile and cancellation discriminators in one existing case"
)]
fn speed_spell_uses_exact_countdown_speeds_sound_trail_and_manual_cancel() {
    assert_eq!(
        SPEED_SPELL_PROFILES,
        [
            SpeedSpellProfile {
                tier: 0,
                selector: 2,
                mana_cost: 1_000,
                max_mana_requirement: 0,
                activation_ticks: 301,
            },
            SpeedSpellProfile {
                tier: 1,
                selector: 3,
                mana_cost: 2_500,
                max_mana_requirement: 0,
                activation_ticks: 451,
            },
            SpeedSpellProfile {
                tier: 2,
                selector: 4,
                mana_cost: 5_000,
                max_mana_requirement: 20_000,
                activation_ticks: 501,
            },
        ]
    );
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    let actor = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar");
    actor.active = true;
    actor.collected = true;
    actor.source_entity_index = 900;
    actor.phase = 0;
    actor.state_value = i32::from(SPEED_SPELL_ACTIVATION_TICKS);
    let mut context = FlightContext {
        spell_fire: Some(crate::SpellFireContext {
            holders: vec![SpellActivationHolder {
                entity_index: 900,
                model: SPEED_SPELL_FAMILY,
                active_value: SPEED_SPELL_ACTIVATION_TICKS.cast_signed(),
                activation_value: SPEED_SPELL_ACTIVATION_TICKS,
                ..SpellActivationHolder::default()
            }],
            ..crate::SpellFireContext::default()
        }),
        speed_spell_holder: Some(SpellHolder {
            entity_index: 900,
            active_value: SPEED_SPELL_ACTIVATION_TICKS.cast_signed(),
        }),
        ..FlightContext::default()
    };
    let mut state = FlightState {
        entity_index: 152,
        target_speed: crate::PLAYER_MIN_SPEED,
        actual_speed: crate::PLAYER_MIN_SPEED,
        tick: 0,
        ..FlightState::default()
    };
    let preserved_speed_flags = 0x4000_0000;
    mission.arena.slots[900].control_flags = preserved_speed_flags;

    mission.dispatch_speed_holder_slot(900, &mut state, &mut context);
    assert_eq!(state.target_speed, 240);
    assert_eq!(state.actual_speed, 240);
    assert_eq!(mission.speed_holder_active_value(), 300);
    assert_eq!(mission.speed_experience, 1);
    assert_eq!(mission.speed_tier, 0);
    assert_eq!(mission.player_mana_regen, -SPEED_SPELL_MANA_COST);
    assert_eq!(
        mission.arena.slots[900].control_flags,
        preserved_speed_flags | SPEED_SOUND_LATCH_FLAG,
        "the first Speed tick preserves other source flags while setting the sound latch"
    );
    assert_eq!(mission.exit_palette_submode, EXIT_PALETTE_NONE);
    assert_eq!(
        context.events,
        [crate::FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::SpeedSpellActivation,
            entity_index: 152,
            player_index: -1,
            sound_id: EXIT_ACCELERATION_SOUND,
        }]
    );
    assert_eq!(mission.speed_trails().len(), 1);
    let trail = mission.speed_trails()[0];
    assert_ne!(trail.id, 0);
    assert_ne!(trail.source_entity_index, 0);
    assert_eq!(trail.position, state.position);
    assert_eq!(trail.owner_entity_index, 152);
    assert_eq!(trail.class, SPEED_TRAIL_CLASS);
    assert_eq!(trail.model, SPEED_TRAIL_MODEL);
    assert_eq!(trail.action, SPEED_TRAIL_ACTION);
    assert_eq!(trail.life, SPEED_TRAIL_LIFE);
    assert!(trail.active);
    assert_eq!(
        mission.arena.pool.occupant(trail.source_entity_index),
        Some(SourceOccupant::SpeedTrail(trail.id))
    );
    let source_record = mission.arena.slots[usize::from(trail.source_entity_index)];
    assert!(source_record.active);
    assert_eq!(source_record.class, SPEED_TRAIL_CLASS);
    assert_eq!(source_record.model, SPEED_TRAIL_MODEL);
    assert_eq!(source_record.action, SPEED_TRAIL_ACTION);
    assert_eq!(
        source_record.phase,
        trail.source_entity_index.to_le_bytes()[0]
    );

    mission.step_speed_trail_slot(trail.source_entity_index);
    assert_eq!(mission.speed_trails()[0].life, 31);

    context.events.clear();
    mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar")
        .phase = 1;
    state.tick = 1;
    mission.dispatch_speed_holder_slot(900, &mut state, &mut context);
    assert_eq!(state.target_speed, 160);
    assert_eq!(state.actual_speed, 160);
    assert_eq!(mission.speed_holder_active_value(), 299);
    assert_ne!(
        mission.arena.slots[900].control_flags & SPEED_SOUND_LATCH_FLAG,
        0,
        "activation minus one keeps the source sound latch set"
    );
    assert!(context.events.is_empty());
    mission.step_speed_trail_slot(trail.source_entity_index);

    mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar")
        .phase = 0;
    state.speed_changed_flag = 1;
    mission.player_mana_regen = 321;
    let trails_before_cancel = mission.speed_trails().len();
    mission.dispatch_speed_holder_slot(900, &mut state, &mut context);
    assert_eq!(state.target_speed, 80);
    assert_eq!(state.actual_speed, 80);
    assert_eq!(mission.speed_holder_active_value(), 0);
    assert_eq!(
        mission.player_mana_regen, 321,
        "manual cancellation skips Speed mana scheduling"
    );
    assert_eq!(
        mission.arena.slots[900].control_flags, preserved_speed_flags,
        "manual expiry clears only the Speed sound latch"
    );
    assert!(mission.active_speed_profile.is_none());
    assert_eq!(mission.exit_palette_submode, EXIT_PALETTE_NONE);
    assert_eq!(
        mission.speed_trails().len(),
        trails_before_cancel,
        "manual cancellation skips the normal action-2 trail branch"
    );
    assert_eq!(mission.speed_trails()[0].life, 30);
    for _ in 0..32 {
        mission.step_speed_trail_slot(trail.source_entity_index);
    }
    assert_eq!(mission.speed_trails()[0].life, -2);
    assert!(
        !mission.speed_trails()[0].active,
        "class-10/model-2 keeps aging after manual Speed cancellation"
    );
    assert!(mission.arena.pool.disabled[usize::from(trail.source_entity_index)]);
    assert_ne!(
        mission.arena.slots[usize::from(trail.source_entity_index)].control_flags
            & SOURCE_DISABLED_FLAG,
        0
    );
    mission.cleanup_pending_allocations();
    assert!(mission.speed_trails().is_empty());
    assert_eq!(mission.arena.pool.occupant(trail.source_entity_index), None);
    assert!(!mission.arena.slots[usize::from(trail.source_entity_index)].active);

    for (tier, direction, first_speed, sustain_speed, expected_trails) in
        [(1, 1, 320, 240, 113), (2, -1, -400, -320, 126)]
    {
        let profile = speed_spell_profile(tier);
        let (mut mission, mut state, mut context) =
            configured_isolated_speed_profile_case(tier, direction * crate::PLAYER_MIN_SPEED);
        if tier == 2 {
            mission.castle_exists = true;
            mission.castle_mana = profile.max_mana_requirement;
        }
        let armed_hash = mission.source_arena_hash_v1();
        let mut without_active_profile = mission.clone();
        without_active_profile.active_speed_profile = None;
        assert_ne!(
            armed_hash,
            without_active_profile.source_arena_hash_v1(),
            "activation captures the future-affecting Speed profile before holder dispatch"
        );

        mission.dispatch_speed_holder_slot(900, &mut state, &mut context);

        assert_eq!(state.target_speed, first_speed);
        assert_eq!(state.actual_speed, first_speed);
        assert_eq!(
            mission.speed_holder_active_value(),
            profile.activation_ticks.cast_signed() - 1
        );
        assert_eq!(
            context.events,
            [crate::FlightEvent::PrepareSound {
                audio_site: crate::MissionAudioSite::SpeedSpellActivation,
                entity_index: 152,
                player_index: -1,
                sound_id: EXIT_ACCELERATION_SOUND,
            }]
        );
        assert_ne!(
            mission.source_arena_hash_v1(),
            armed_hash,
            "holder countdown and trail allocation change authoritative state"
        );
        let active_hash = mission.source_arena_hash_v1();
        let mut changed_profile = mission.clone();
        changed_profile
            .active_speed_profile
            .as_mut()
            .expect("active Speed profile")
            .selector += 1;
        assert_ne!(
            changed_profile.source_arena_hash_v1(),
            active_hash,
            "the hash distinguishes different active Speed selectors"
        );

        context.events.clear();
        for phase in 1..profile.activation_ticks {
            mission
                .actors
                .iter_mut()
                .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
                .expect("Speed holder")
                .phase = phase.to_le_bytes()[0];
            mission.dispatch_speed_holder_slot(900, &mut state, &mut context);
            if phase == 1 {
                assert_eq!(state.target_speed, sustain_speed);
                assert_eq!(state.actual_speed, sustain_speed);
            }
        }
        assert_eq!(mission.speed_holder_active_value(), 0);
        assert_eq!(
            state.target_speed,
            direction * crate::PLAYER_MIN_SPEED,
            "natural expiry restores the signed normal speed"
        );
        assert_eq!(state.actual_speed, state.target_speed);
        assert_eq!(mission.speed_trails().len(), expected_trails);
        assert!(
            mission
                .speed_trails()
                .iter()
                .all(|trail| trail.life == SPEED_TRAIL_LIFE),
            "every tier uses the class-10/model-2 lifetime"
        );
        assert!(context.events.is_empty());
        assert_eq!(mission.speed_experience, 1);
        assert!(mission.active_speed_profile.is_none());
        assert_eq!(
            mission.arena.slots[900].control_flags & SPEED_SOUND_LATCH_FLAG,
            0,
            "natural expiry leaves the source sound latch clear"
        );
    }

    let (mut failed_allocation, mut failed_state, mut failed_context) =
        configured_isolated_speed_profile_case(1, crate::PLAYER_MIN_SPEED);
    failed_allocation.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    failed_allocation.player_mana_regen = -75;
    failed_allocation.dispatch_speed_holder_slot(900, &mut failed_state, &mut failed_context);
    assert_eq!(failed_state.target_speed, 320);
    assert_eq!(failed_allocation.speed_holder_active_value(), 450);
    assert!(failed_allocation.speed_trails().is_empty());
    assert_eq!(
        failed_allocation.player_mana_regen, -2_575,
        "a successful first tick schedules its cost even when trail allocation fails"
    );

    let (mut charged, mut charged_state, mut charged_context) =
        configured_isolated_speed_profile_case(1, crate::PLAYER_MIN_SPEED);
    charged.dispatch_speed_holder_slot(900, &mut charged_state, &mut charged_context);
    assert_eq!(charged.player_mana_regen, -2_500);
    let mana_before_charge = charged.player_mana;
    charged.begin_source_turn_at(charged_state.position);
    charged.dispatch_source_slot(
        &FlatWorld,
        &charged_state,
        charged_state.entity_index,
        false,
        false,
        None,
    );
    assert_eq!(
        charged.player_mana,
        mana_before_charge - 2_500,
        "the next player source pass applies the scheduled Speed cost"
    );
    assert!(charged.player_mana_regen > 0);
    charged
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Speed holder")
        .phase = 1;
    charged_context.events.clear();
    charged.dispatch_speed_holder_slot(900, &mut charged_state, &mut charged_context);
    assert_eq!(
        charged.player_mana_regen, 0,
        "a successful sustain tick cancels positive player mana regeneration"
    );

    let (mut retrigger, mut retrigger_state, mut retrigger_context) =
        configured_isolated_speed_profile_case(1, crate::PLAYER_MIN_SPEED);
    retrigger.dispatch_speed_holder_slot(900, &mut retrigger_state, &mut retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 450);
    assert_eq!(retrigger.speed_experience, 1);
    assert_ne!(
        retrigger.arena.slots[900].control_flags & SPEED_SOUND_LATCH_FLAG,
        0
    );
    assert_eq!(
        retrigger_context.events,
        [FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::SpeedSpellActivation,
            entity_index: 152,
            player_index: -1,
            sound_id: EXIT_ACCELERATION_SOUND,
        }]
    );

    retrigger_context.events.clear();
    let evidence = crate::step_outer_turn_with_context(
        &mut retrigger_state,
        crate::PlayerCommand {
            flags: 0x10,
            ..crate::PlayerCommand::default()
        },
        0,
        FlightProfile {
            passive_vertical_step: 0,
            ..FlightProfile::OUTDOOR
        },
        &FlatWorld,
        &mut retrigger_context,
    );
    assert_eq!(evidence.len(), 1);
    assert_eq!(
        retrigger_context
            .spell_fire
            .as_ref()
            .expect("spell context")
            .accepted_models,
        [SPEED_SPELL_FAMILY]
    );
    retrigger.capture_spell_holder_active_values(&retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 451);
    retrigger_context.events.clear();
    retrigger.dispatch_speed_holder_slot(900, &mut retrigger_state, &mut retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 450);
    assert_eq!(retrigger.speed_experience, 2);
    assert!(
        retrigger_context.events.is_empty(),
        "an immediate active retrigger repeats XP but the set source latch suppresses sound"
    );
    assert_eq!(retrigger.player_mana_regen, -5_000);

    retrigger.dispatch_speed_holder_slot(900, &mut retrigger_state, &mut retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 449);
    assert_ne!(
        retrigger.arena.slots[900].control_flags & SPEED_SOUND_LATCH_FLAG,
        0,
        "451 to 450 and 450 to 449 retain the latch"
    );
    retrigger.dispatch_speed_holder_slot(900, &mut retrigger_state, &mut retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 448);
    assert_eq!(
        retrigger.arena.slots[900].control_flags & SPEED_SOUND_LATCH_FLAG,
        0,
        "the successful 449 to 448 tick clears the tier-one source latch"
    );

    retrigger_context.events.clear();
    crate::step_outer_turn_with_context(
        &mut retrigger_state,
        crate::PlayerCommand {
            flags: 0x10,
            ..crate::PlayerCommand::default()
        },
        0,
        FlightProfile {
            passive_vertical_step: 0,
            ..FlightProfile::OUTDOOR
        },
        &FlatWorld,
        &mut retrigger_context,
    );
    retrigger.capture_spell_holder_active_values(&retrigger_context);
    assert_eq!(retrigger.speed_holder_active_value(), 451);
    retrigger_context.events.clear();
    retrigger.dispatch_speed_holder_slot(900, &mut retrigger_state, &mut retrigger_context);
    assert_eq!(retrigger.speed_experience, 3);
    assert_eq!(retrigger.speed_holder_active_value(), 450);
    assert_eq!(retrigger.player_mana_regen, -7_500);
    assert_eq!(
        retrigger_context.events,
        [FlightEvent::PrepareSound {
            audio_site: crate::MissionAudioSite::SpeedSpellActivation,
            entity_index: 152,
            player_index: -1,
            sound_id: EXIT_ACCELERATION_SOUND,
        }],
        "active retrigger emits sound again after the source latch clears"
    );

    let (mut queued, mut queued_state, mut queued_context) =
        configured_isolated_speed_profile_case(1, crate::PLAYER_MIN_SPEED);
    queued.dispatch_speed_holder_slot(900, &mut queued_state, &mut queued_context);
    crate::latch_command_with_context(
        &mut queued_state,
        crate::PlayerCommand {
            opcode: 31,
            argument_1: SPEED_SPELL_FAMILY.cast_signed(),
            argument_2: 2,
            ..crate::PlayerCommand::default()
        },
        &mut queued_context,
    );
    queued.sync_collected_spell_holders(&mut queued_context);
    let queued_holder = queued_context
        .spell_fire
        .as_ref()
        .expect("spell context")
        .holders
        .iter()
        .find(|holder| holder.entity_index == 900)
        .expect("Speed holder");
    assert_eq!(queued_holder.level_gate, 2);
    assert_eq!(queued_holder.activation_value, 451);
    assert_eq!(queued_holder.mana_cost, 2_500);
    queued.dispatch_speed_holder_slot(900, &mut queued_state, &mut queued_context);
    assert_eq!(
        queued_state.target_speed, 240,
        "mid-cast tier changes cannot mutate the active tier-one selector"
    );
    queued_context
        .spell_fire
        .as_mut()
        .expect("spell context")
        .holders
        .iter_mut()
        .find(|holder| holder.entity_index == 900)
        .expect("Speed holder")
        .active_value = 1;
    queued.capture_spell_holder_active_values(&queued_context);
    queued.dispatch_speed_holder_slot(900, &mut queued_state, &mut queued_context);
    queued.sync_collected_spell_holders(&mut queued_context);
    let queued_holder = queued_context
        .spell_fire
        .as_ref()
        .expect("spell context")
        .holders
        .iter()
        .find(|holder| holder.entity_index == 900)
        .expect("Speed holder");
    assert_eq!(queued_holder.activation_value, 501);
    assert_eq!(queued_holder.mana_cost, 5_000);

    for (experience, expected_experience, expected_tier) in [(399, 400, 1), (1_199, 1_200, 2)] {
        let (mut progression, mut progression_state, mut progression_context) =
            configured_isolated_speed_profile_case(0, crate::PLAYER_MIN_SPEED);
        progression.speed_experience = experience;
        progression.speed_tier = expected_tier - 1;
        progression.dispatch_speed_holder_slot(
            900,
            &mut progression_state,
            &mut progression_context,
        );
        assert_eq!(progression.speed_experience, expected_experience);
        assert_eq!(progression.speed_tier, expected_tier);
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the accepted PLAN-20 inventory keeps reward accounting in one production-path test"
)]
fn experience_scroll_awards_every_enabled_level_one_spell_and_recomputes_tiers() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    mission.activate_group(4);
    mission.has_castle_spell = true;
    mission.has_speed_spell = true;
    mission.fireball_experience = 398;
    mission.possession_experience = 598;
    mission.castle_experience = 38;
    mission.speed_experience = 398;
    let scroll = mission
        .actors
        .iter()
        .find(|actor| actor.kind == Level1ActorKind::ExperienceScroll && actor.active)
        .copied()
        .expect("group four creates the Level 1 experience scroll");
    let player = FlightState {
        entity_index: 152,
        position: Position {
            z: 0,
            ..scroll.position
        },
        ..FlightState::default()
    };

    mission.update_experience_scroll_slot(&FlatWorld, &player, scroll.source_entity_index);

    assert_eq!(
        (
            mission.fireball_experience,
            mission.possession_experience,
            mission.castle_experience,
            mission.speed_experience,
        ),
        (402, 602, 42, 402)
    );
    assert_eq!(
        (
            mission.fireball_tier,
            mission.possession_tier,
            mission.castle_tier,
            mission.speed_tier,
        ),
        (1, 1, 1, 1)
    );
    assert!(mission.events.iter().any(|event| matches!(
        event,
        Level1MissionEvent::MissionSound {
            sound_id: EXPERIENCE_SCROLL_SOUND,
            source_entity_index: 0,
            ..
        }
    )));
    assert_eq!(
        (
            mission.player_notification_active,
            mission.player_notification_id,
            mission.player_notification_state,
            mission.player_notification_timer,
        ),
        (
            true,
            ABILITY_IMPROVED_NAME_SELECTOR_BASE + 16,
            ABILITY_IMPROVED_NOTIFICATION_STATE,
            ABILITY_IMPROVED_NOTIFICATION_TIMER,
        ),
        "ascending source-family refresh leaves Castle (family 16) as the final notification"
    );
    assert!(matches!(
        mission.events.as_slice(),
        [
            Level1MissionEvent::MissionSound {
                sound_id: EXPERIENCE_SCROLL_SOUND,
                ..
            },
            Level1MissionEvent::AbilityImproved {
                source_family: 0,
                ..
            },
            Level1MissionEvent::MissionSound { sound_id: 61, .. },
            Level1MissionEvent::AbilityImproved {
                source_family: 1,
                ..
            },
            Level1MissionEvent::MissionSound { sound_id: 61, .. },
            Level1MissionEvent::AbilityImproved {
                source_family: 3,
                ..
            },
            Level1MissionEvent::MissionSound { sound_id: 61, .. },
            Level1MissionEvent::AbilityImproved {
                source_family: 16,
                ..
            },
            Level1MissionEvent::MissionSound { sound_id: 61, .. },
        ]
    ));

    assert_eq!(SPELL_JAR_REWARD_EXPERIENCE, EXPECTED_SOURCE_EXPERIENCE);
    assert_eq!(
        SPELL_JAR_REWARD_SOURCE_FAMILY_BY_LEVEL1_FAMILY,
        [0, 1, 16, 3]
    );
    assert_eq!(
        (
            SPEED_TIER_THRESHOLDS_SINGLE_PLAYER[1]
                / SPELL_JAR_REWARD_EXPERIENCE[usize::from(SPEED_SPELL_FAMILY)],
            SPEED_TIER_THRESHOLDS_SINGLE_PLAYER[2]
                / SPELL_JAR_REWARD_EXPERIENCE[usize::from(SPEED_SPELL_FAMILY)],
        ),
        (200, 600),
        "without cast XP, even action-98 pulses unlock Speed tiers one and two after 200 and 600 awards"
    );
    assert_eq!(spell_jar_reward_experience(-513), -1);
    assert_eq!(spell_jar_reward_experience(-511), 0);
    assert_eq!(SPELL_JAR_REWARD_SPHERE_COUNT, 3);
    let reward_position = Position {
        x: 12_000,
        y: 14_000,
        z: 500,
    };
    let reward_player = FlightState {
        entity_index: 152,
        position: Position {
            x: 20_000,
            y: 20_000,
            z: 1_000,
        },
        ..FlightState::default()
    };
    let mut full_reward = None;
    for (success_count, free_stack) in [
        (3_usize, &[703, 702, 701][..]),
        (2, &[702, 701][..]),
        (1, &[701][..]),
        (0, &[][..]),
    ] {
        let mut reward = template.session(10_000, 2_000);
        reward.arena.pool = Level1SourcePool::from_free_stack(free_stack).unwrap();
        reward.fireball_experience = 398;
        reward.possession_experience = 598;
        reward.castle_experience = 38;
        reward.speed_experience = 398;
        install_spell_jar_reward_source(&mut reward, 600, 0, 0x1234, reward_position);
        reward.begin_source_turn_at(reward_player.position);
        reward.dispatch_source_slot(&FlatWorld, &reward_player, 600, false, false, None);

        assert_eq!(
            reward
                .mana_spheres
                .iter()
                .map(|sphere| {
                    (
                        sphere.source_entity_index,
                        sphere.velocity_x,
                        sphere.velocity_y,
                        sphere.vertical_velocity,
                        sphere.yaw,
                        sphere.mana,
                    )
                })
                .collect::<Vec<_>>(),
            EXPECTED_SPHERES[..success_count],
            "fixed source-derived sphere vector mismatch for {success_count} successes"
        );
        // Independent source32CF0 vector: every successful allocation
        // consumes five parent draws; draw3 selects color and draw4 mana.
        // 49CD0 copies the selected particle's speed/rotation halves.
        assert_eq!(
            reward
                .mana_spheres
                .iter()
                .map(|sphere| (
                    sphere.particle_index,
                    sphere.collision_yaw,
                    sphere.collision_pitch,
                    sphere.collision_roll,
                    sphere.collision_fov,
                ))
                .collect::<Vec<_>>(),
            [
                (163, 75, 0, 0, 75),
                (121, 25, 0, 0, 25),
                (129, 25, 0, 0, 25)
            ][..success_count],
            "reward spheres retain the explicit source49CD0 write, not a recomputed36920 shape"
        );
        // Independent sub_32CF0 source packet: the five successive parent
        // draws set speed, vertical velocity, color, mana and yaw. NewEvent
        // seeds the child separately; 4A190/500C0 map it before the source
        // writes the protected bit, 140 life, and roll=yaw.
        assert_eq!(
            reward.mana_spheres.iter().map(|sphere| (
                sphere.source_entity_index, sphere.action, sphere.actual_speed,
                sphere.yaw, sphere.roll, sphere.max_life, sphere.life,
                sphere.control_flags, sphere.player_entity_index, sphere.phase,
            )).collect::<Vec<_>>(),
            [
                (701, 41, 147, 1743, 1743, 140, 140, 0x200c, 0, 189),
                (702, 41, 64, 970, 970, 140, 140, 0x200c, 0, 190),
                (703, 41, 233, 1317, 1317, 140, 140, 0x200c, 0, 191),
            ][..success_count],
            "the allocated source packets retain the source birth values"
        );
        for sphere in &reward.mana_spheres {
            let source = &reward.arena.slots[usize::from(sphere.source_entity_index)];
            assert_eq!((source.class, source.model, source.action, source.phase, source.control_flags),
                (10, 39, 41, sphere.phase, 0x200c));
        }
        assert!(reward.mana_spheres.iter().all(|sphere| {
            sphere.position
                == Position {
                    z: 96,
                    ..reward_position
                }
                && sphere.owner_entity_index == 0
                && sphere.life == 140
                && sphere.max_life == 140
                && sphere.roll == sphere.yaw
                && sphere.control_flags & 0x2000 != 0
        }));
        assert_eq!(
            reward
                .events
                .iter()
                .filter_map(|event| match event {
                    Level1MissionEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana,
                    } => Some((*sphere_id, *source_entity_index, *mana)),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            EXPECTED_SPHERES[..success_count]
                .iter()
                .map(|sphere| (u32::from(sphere.0), 600, sphere.5))
                .collect::<Vec<_>>(),
            "slot 98 event order mismatch for {success_count} successes"
        );
        assert_eq!(
            reward.arena.slots[600].entity_rng,
            EXPECTED_PARENT_RNG[success_count],
            "parent RNG must advance exactly {} draws",
            success_count * 5
        );
        assert_eq!(
            (
                reward.fireball_experience,
                reward.possession_experience,
                reward.castle_experience,
                reward.speed_experience,
            ),
            (421, 607, 42, 400),
            "even-phase progression is independent of allocation success count"
        );
        assert_eq!(
            (
                reward.fireball_tier,
                reward.possession_tier,
                reward.castle_tier,
                reward.speed_tier,
            ),
            (1, 1, 1, 1)
        );
        assert_eq!(
            reward.spell_jar_reward_experience_order(),
            EXPECTED_SOURCE_EXPERIENCE
                .iter()
                .copied()
                .enumerate()
                .map(|(family, amount)| (u8::try_from(family).unwrap(), amount))
                .collect::<Vec<_>>(),
            "all 26 source families must remain observable in ascending order"
        );
        if success_count == 3 {
            full_reward = Some(reward);
        }
    }
    for (
        possession_before,
        speed_before,
        expected_possession,
        expected_speed,
        expected_possession_tier,
        expected_speed_tier,
    ) in [(591, 397, 600, 399, 1, 0), (590, 398, 599, 400, 0, 1)]
    {
        let mut independent = template.session(10_000, 2_000);
        independent.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
        independent.possession_experience = possession_before;
        independent.speed_experience = speed_before;
        install_spell_jar_reward_source(&mut independent, 600, 0, 0x1234, reward_position);
        independent.begin_source_turn_at(reward_player.position);
        independent.dispatch_source_slot(&FlatWorld, &reward_player, 600, false, false, None);
        assert_eq!(
            (
                independent.possession_experience,
                independent.speed_experience,
                independent.possession_tier,
                independent.speed_tier,
            ),
            (
                expected_possession,
                expected_speed,
                expected_possession_tier,
                expected_speed_tier,
            ),
            "source family 1 Possession and source family 3 Speed advance independently"
        );
    }

    for (
        speed_before,
        tier_before,
        unlocked_tier,
        activation_ticks,
        mana_cost,
        max_mana_requirement,
        first_speed,
    ) in [
        (398, 0, 1, 451, 2_500, 0, 320),
        (1_198, 1, 2, 501, 5_000, 20_000, 400),
    ] {
        let mut reachable = template.session(30_000, 30_000);
        reachable.has_speed_spell = true;
        reachable.speed_experience = speed_before;
        reachable.speed_tier = tier_before;
        let speed_actor = reachable
            .actors
            .iter_mut()
            .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
            .expect("Level 1 Speed jar");
        speed_actor.active = true;
        speed_actor.collected = true;
        speed_actor.visible = false;
        speed_actor.source_entity_index = 900;
        speed_actor.action = SPELL_HOLDER_ACTIONS[usize::from(SPEED_SPELL_FAMILY)];
        speed_actor.state_value = 0;
        reachable.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
        install_spell_jar_reward_source(&mut reachable, 600, 0, 0x1234, reward_position);
        reachable.begin_source_turn_at(reward_player.position);
        reachable.dispatch_source_slot(&FlatWorld, &reward_player, 600, false, false, None);
        assert_eq!(reachable.speed_experience, speed_before + 2);
        assert_eq!(reachable.speed_tier, unlocked_tier);

        let mut reachable_context = FlightContext {
            spell_fire: Some(crate::SpellFireContext::default()),
            ..FlightContext::default()
        };
        reachable.sync_collected_spell_holders(&mut reachable_context);
        assert_eq!(
            reachable_context
                .spell_fire
                .as_ref()
                .expect("spell context")
                .spell_levels[usize::from(SPEED_SPELL_FAMILY)],
            unlocked_tier
        );
        let mut reachable_state = FlightState {
            entity_index: 152,
            target_speed: crate::PLAYER_MIN_SPEED,
            actual_speed: crate::PLAYER_MIN_SPEED,
            ..FlightState::default()
        };
        crate::latch_command_with_context(
            &mut reachable_state,
            crate::PlayerCommand {
                opcode: 31,
                argument_1: SPEED_SPELL_FAMILY.cast_signed(),
                argument_2: unlocked_tier,
                ..crate::PlayerCommand::default()
            },
            &mut reachable_context,
        );
        reachable.sync_collected_spell_holders(&mut reachable_context);
        let refreshed_holder = reachable_context
            .spell_fire
            .as_ref()
            .expect("spell context")
            .holders
            .iter()
            .find(|holder| holder.entity_index == 900)
            .expect("Speed holder");
        assert_eq!(refreshed_holder.level_gate, unlocked_tier);
        assert_eq!(refreshed_holder.activation_value, activation_ticks);
        assert_eq!(refreshed_holder.mana_cost, mana_cost);
        assert_eq!(
            speed_spell_profile(refreshed_holder.level_gate).max_mana_requirement,
            max_mana_requirement
        );

        if max_mana_requirement != 0 {
            reachable.castle_exists = true;
            reachable.castle_mana = max_mana_requirement;
        }
        reachable.sync_speed_holder_projection(&mut reachable_state, &mut reachable_context);
        reachable_context.events.clear();
        let evidence = crate::step_outer_turn_with_context(
            &mut reachable_state,
            crate::PlayerCommand {
                flags: 0x10,
                ..crate::PlayerCommand::default()
            },
            0,
            FlightProfile {
                passive_vertical_step: 0,
                ..FlightProfile::OUTDOOR
            },
            &FlatWorld,
            &mut reachable_context,
        );
        assert_eq!(evidence.len(), 1);
        assert!(reachable_context.events.iter().any(|event| matches!(
            event,
            FlightEvent::RequestSpellActivation {
                source: SpellFireSource::Left,
                holder_entity_index: 900,
                direction_mask: 256,
            }
        )));
        assert_eq!(
            reachable_context
                .spell_fire
                .as_ref()
                .expect("spell context")
                .accepted_models,
            [SPEED_SPELL_FAMILY],
            "the normal left-hand cast path accepts the selected Speed holder"
        );
        reachable.capture_spell_holder_active_values(&reachable_context);
        assert_eq!(
            reachable.active_speed_profile,
            Some(speed_spell_profile(unlocked_tier))
        );
        assert_eq!(
            reachable.speed_holder_active_value(),
            activation_ticks.cast_signed()
        );
        reachable_context.events.clear();
        reachable.dispatch_speed_holder_slot(900, &mut reachable_state, &mut reachable_context);
        assert_eq!(reachable_state.target_speed, first_speed);
        assert_eq!(reachable_state.actual_speed, first_speed);
        assert_eq!(
            reachable.speed_holder_active_value(),
            activation_ticks.cast_signed() - 1
        );
        assert_eq!(
            reachable.speed_experience,
            speed_before + 3,
            "the real first cast tick adds one XP after the action-98 award"
        );
        assert_eq!(reachable.player_mana_regen, -mana_cost);
        assert_eq!(
            reachable_context.events,
            [FlightEvent::PrepareSound {
                audio_site: crate::MissionAudioSite::SpeedSpellActivation,
                entity_index: reachable_state.entity_index,
                player_index: -1,
                sound_id: EXIT_ACCELERATION_SOUND,
            }]
        );
    }
    let mut reward = full_reward.expect("three-success reward case");
    // Independently freeze the little-endian FNV-1a contribution of the
    // three source life packets, including their sorted source-slot order.
    let mut lifetime_packet = b"temporary-mana-sphere-life\0".to_vec();
    lifetime_packet.extend_from_slice(&3_u32.to_le_bytes());
    for sphere in &reward.mana_spheres {
        lifetime_packet.extend_from_slice(&sphere.source_entity_index.to_le_bytes());
        lifetime_packet.extend_from_slice(&sphere.life.to_le_bytes());
        lifetime_packet.extend_from_slice(&sphere.max_life.to_le_bytes());
        lifetime_packet.extend_from_slice(&sphere.control_flags.to_le_bytes());
    }
    let lifetime_hash = lifetime_packet.into_iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    assert_eq!(lifetime_hash, 0xecd3_7d31_d2b3_25bc);
    let reward_hash = reward.source_arena_hash_v1();
    assert_eq!(
        reward_hash, 0x347c_f1c1_370e_f445,
        "the arena digest includes source roll, protected sphere life/flags, particle axes and topology"
    );
    let mut changed_reward_flags = reward.clone();
    changed_reward_flags.mana_spheres[0].control_flags ^= 0x0100_0000;
    assert_ne!(changed_reward_flags.source_arena_hash_v1(), reward_hash,
        "the digest retains the source fade flags on the live sphere");
    let mut changed_reward_max_life = reward.clone();
    changed_reward_max_life.mana_spheres[0].max_life -= 1;
    assert_ne!(changed_reward_max_life.source_arena_hash_v1(), reward_hash,
        "the digest retains the source maximum life");
    let mut changed_particle = reward.clone();
    changed_particle.mana_spheres[0].particle_index = 53;
    assert_ne!(
        changed_particle.source_arena_hash_v1(),
        reward_hash,
        "identical mana/owner with a different retained particle must hash differently"
    );
    let mut reordered_experience = reward.clone();
    reordered_experience
        .spell_jar_reward_experience_order
        .swap(0, 1);
    assert_ne!(
        reordered_experience.source_arena_hash_v1(),
        reward_hash,
        "source-arena digest covers all 26 awards and their order"
    );
    let mut changed_temporary_life = reward.clone();
    changed_temporary_life.mana_spheres.iter_mut()
        .find(|sphere| sphere.source_entity_index == 701)
        .expect("temporary sphere").life -= 1;
    assert_ne!(
        changed_temporary_life.source_arena_hash_v1(),
        reward_hash,
        "source-arena digest covers temporary sphere life"
    );
    reward.mana_spheres.iter_mut()
        .find(|sphere| sphere.source_entity_index == 701)
        .expect("first slot-98 sphere is temporary").life = 1;
    reward.dispatch_source_slot(&FlatWorld, &reward_player, 701, false, false, None);
    assert_eq!(reward.mana_spheres.iter().find(|sphere| sphere.source_entity_index == 701).unwrap().life, 0);
    assert!(
        reward
            .mana_spheres
            .iter()
            .find(|sphere| sphere.source_entity_index == 701)
            .is_some_and(|sphere| sphere.pending_delete),
        "temporary sphere disables at source life zero"
    );
    assert_ne!(
        reward.arena.slots[701].control_flags & SOURCE_DISABLED_FLAG,
        0
    );
    assert_eq!(
        reward.mana_spheres.len(),
        3,
        "temporary sphere does not merge with its colocated siblings"
    );

    let mut odd = template.session(10_000, 2_000);
    odd.arena.pool = Level1SourcePool::from_free_stack(&[702, 701]).unwrap();
    install_spell_jar_reward_source(&mut odd, 600, 1, 0x1234, reward_position);
    odd.begin_source_turn_at(reward_player.position);
    odd.dispatch_source_slot(&FlatWorld, &reward_player, 600, false, false, None);
    assert_eq!(
        odd.mana_spheres
            .iter()
            .map(|sphere| {
                (
                    sphere.source_entity_index,
                    sphere.velocity_x,
                    sphere.velocity_y,
                    sphere.vertical_velocity,
                    sphere.yaw,
                    sphere.mana,
                )
            })
            .collect::<Vec<_>>(),
        EXPECTED_SPHERES[..2],
        "odd phase does not suppress sphere allocation"
    );
    assert_eq!(odd.arena.slots[600].entity_rng, 0xc3ca);
    assert_eq!(
        (
            odd.fireball_experience,
            odd.possession_experience,
            odd.castle_experience,
            odd.speed_experience,
        ),
        (0, 0, 0, 0),
        "odd source phase suppresses only progression, not allocation attempts"
    );
    assert!(odd.spell_jar_reward_experience_order().is_empty());

    let expected_order = EXPECTED_SOURCE_EXPERIENCE
        .iter()
        .copied()
        .enumerate()
        .map(|(family, amount)| (u8::try_from(family).unwrap(), amount))
        .collect::<Vec<_>>();
    let mut repeated = template.session(10_000, 2_000);
    repeated.arena.pool = Level1SourcePool::from_free_stack(&[]).unwrap();
    install_spell_jar_reward_source(&mut repeated, 600, 0, 0x1234, reward_position);
    for (dispatch, expected_phase, expected_experience, expected_order_len) in [
        (1, 1, (23, 9, 4, 2), 26),
        (2, 2, (23, 9, 4, 2), 26),
        (3, 3, (46, 18, 8, 4), 52),
    ] {
        repeated.begin_source_turn_at(reward_player.position);
        repeated.dispatch_source_slot(&FlatWorld, &reward_player, 600, false, false, None);
        let actor = repeated
            .actors
            .iter()
            .find(|actor| actor.source_entity_index == 600)
            .expect("repeated action-98 source actor");
        assert_eq!(
            (
                repeated.arena.slots[600].phase,
                actor.phase,
                repeated.arena.slots[600].entity_rng,
                actor.entity_rng,
            ),
            (expected_phase, expected_phase, 0x1234, 0x1234),
            "dispatch {dispatch} advances source and actor phase once while zero allocations consume no RNG"
        );
        assert_eq!(
            (
                repeated.fireball_experience,
                repeated.possession_experience,
                repeated.castle_experience,
                repeated.speed_experience,
            ),
            expected_experience,
            "even-odd-even progression cadence mismatch at dispatch {dispatch}"
        );
        assert_eq!(
            repeated.spell_jar_reward_experience_order().len(),
            expected_order_len
        );
        assert!(repeated.mana_spheres.is_empty());
    }
    assert_eq!(
        repeated.spell_jar_reward_experience_order(),
        [expected_order.as_slice(), expected_order.as_slice()].concat(),
        "successive even phases append the full 26-family source order"
    );
}

#[test]
fn level_one_spell_tiers_use_qualified_owned_spells_dat_thresholds() {
    assert_eq!(FIREBALL_TIER_THRESHOLDS_SINGLE_PLAYER, [0, 400, 12_000]);
    assert_eq!(POSSESSION_TIER_THRESHOLDS_SINGLE_PLAYER, [0, 600, 4_800]);
    assert_eq!(CASTLE_TIER_THRESHOLDS_SINGLE_PLAYER, [0, 40, 80]);
    assert_eq!(SPEED_TIER_THRESHOLDS_SINGLE_PLAYER, [0, 400, 1_200]);
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the fixed PLAN-23 inventory keeps final-phase and rejected-gate discriminators in one existing case"
)]
fn speed_final_active_phase_spawns_trail_before_natural_expiry() {
    let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
    let mut mission = template.session(10_000, 2_000);
    let actor = mission
        .actors
        .iter_mut()
        .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
        .expect("Level 1 Speed jar");
    actor.active = true;
    actor.collected = true;
    actor.source_entity_index = 900;
    actor.phase = 0;
    actor.state_value = 1;
    let mut context = FlightContext {
        spell_fire: Some(crate::SpellFireContext {
            holders: vec![SpellActivationHolder {
                entity_index: 900,
                model: SPEED_SPELL_FAMILY,
                active_value: 1,
                activation_value: SPEED_SPELL_ACTIVATION_TICKS,
                ..SpellActivationHolder::default()
            }],
            ..crate::SpellFireContext::default()
        }),
        speed_spell_holder: Some(SpellHolder {
            entity_index: 900,
            active_value: 1,
        }),
        ..FlightContext::default()
    };
    let mut state = FlightState {
        entity_index: 152,
        target_speed: 160,
        actual_speed: 160,
        ..FlightState::default()
    };

    mission.dispatch_speed_holder_slot(900, &mut state, &mut context);

    assert_eq!(state.target_speed, crate::PLAYER_MIN_SPEED);
    assert_eq!(state.actual_speed, crate::PLAYER_MIN_SPEED);
    assert_eq!(mission.speed_holder_active_value(), 0);
    assert_eq!(mission.speed_trails().len(), 1);
    let trail = mission.speed_trails()[0];
    assert_eq!(trail.life, SPEED_TRAIL_LIFE);
    assert_eq!(
        mission.arena.slots[usize::from(trail.source_entity_index)].phase,
        trail.source_entity_index.to_le_bytes()[0]
    );

    let (mut gated, mut gated_state, mut gated_context) =
        configured_isolated_speed_profile_case(2, crate::PLAYER_MIN_SPEED);
    gated.castle_exists = true;
    gated.castle_mana = 19_999;
    gated.dispatch_speed_holder_slot(900, &mut gated_state, &mut gated_context);
    assert_eq!(
        gated_state.target_speed,
        crate::PLAYER_MIN_SPEED,
        "tier two does not apply below the 20,000 Castle-mana requirement"
    );
    assert_eq!(gated.speed_holder_active_value(), 500);
    assert_eq!(gated.speed_experience, 0);
    assert!(gated_context.events.is_empty());
    assert!(gated.speed_trails().is_empty());
    assert_eq!(
        gated.active_speed_profile,
        Some(speed_spell_profile(2)),
        "a rejected active tick still retains the frozen cast profile"
    );
    let gated_regen = gated.player_mana_regen;
    gated.dispatch_speed_holder_slot(900, &mut gated_state, &mut gated_context);
    assert_eq!(
        gated.speed_holder_active_value(),
        499,
        "the Castle-mana requirement is checked again on sustain"
    );
    assert_eq!(gated_state.target_speed, crate::PLAYER_MIN_SPEED);
    assert_eq!(gated.player_mana_regen, gated_regen);
    assert!(gated_context.events.is_empty());
    assert!(gated.speed_trails().is_empty());

    let (mut mana_gated, mut mana_state, mut mana_context) =
        configured_isolated_speed_profile_case(2, crate::PLAYER_MIN_SPEED);
    mana_gated.castle_exists = true;
    mana_gated.castle_mana = 20_000;
    mana_gated.player_mana = 4_999;
    mana_gated.dispatch_speed_holder_slot(900, &mut mana_state, &mut mana_context);
    assert_eq!(mana_state.target_speed, crate::PLAYER_MIN_SPEED);
    assert_eq!(mana_gated.speed_holder_active_value(), 500);
    assert_eq!(mana_gated.speed_experience, 0);
    assert!(mana_context.events.is_empty());
    assert!(mana_gated.speed_trails().is_empty());
    assert!(mana_gated.player_mana_regen > 0);

    mana_gated.dispatch_speed_holder_slot(900, &mut mana_state, &mut mana_context);
    assert_eq!(
        mana_state.target_speed, 320,
        "after an insufficient-total-mana first tick, sustain uses only the nonnegative-mana gate"
    );
    assert_eq!(mana_state.actual_speed, 320);
    assert_eq!(mana_gated.speed_holder_active_value(), 499);
    assert_eq!(mana_gated.speed_experience, 0);
    assert_eq!(mana_gated.player_mana_regen, 0);
    assert!(mana_context.events.is_empty());
    assert_eq!(mana_gated.speed_trails().len(), 1);

    for (player_life, player_mana, rejected_gate) in [(-1, 30_000, "life"), (30_000, -1, "mana")] {
        let (mut sustain_gated, mut sustain_state, mut sustain_context) =
            configured_isolated_speed_profile_case(1, crate::PLAYER_MIN_SPEED);
        sustain_context
            .spell_fire
            .as_mut()
            .expect("spell context")
            .holders
            .iter_mut()
            .find(|holder| holder.entity_index == 900)
            .expect("Speed holder")
            .active_value = 450;
        sustain_gated.capture_spell_holder_active_values(&sustain_context);
        sustain_gated.player_life = player_life;
        sustain_gated.player_mana = player_mana;
        let regen_before = sustain_gated.player_mana_regen;

        sustain_gated.dispatch_speed_holder_slot(900, &mut sustain_state, &mut sustain_context);

        assert_eq!(
            sustain_gated.speed_holder_active_value(),
            449,
            "negative player {rejected_gate} rejects sustain but still decrements the holder"
        );
        assert_eq!(sustain_state.target_speed, crate::PLAYER_MIN_SPEED);
        assert_eq!(sustain_state.actual_speed, crate::PLAYER_MIN_SPEED);
        assert_eq!(sustain_gated.player_mana_regen, regen_before);
        assert!(sustain_context.events.is_empty());
        assert!(sustain_gated.speed_trails().is_empty());
    }
}

#[test]
fn speed_holder_and_trail_follow_source_cursor_order_on_both_sides_of_player() {
    fn configured_case(
        holder_slot: u16,
        trail_slot: u16,
    ) -> (Level1MissionState, FlightState, FlightContext) {
        let template = Level1MissionTemplate::decode(&authored_bytes(), &FlatWorld).unwrap();
        let mut mission = template.session(10_000, 2_000);
        mission.arena.pool = Level1SourcePool::from_free_stack(&[trail_slot]).unwrap();
        let (authored_index, class, model, action, phase) = {
            let actor = mission
                .actors
                .iter_mut()
                .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
                .expect("Level 1 Speed jar");
            actor.active = true;
            actor.collected = true;
            actor.source_entity_index = holder_slot;
            actor.phase = holder_slot.to_le_bytes()[0];
            actor.state_value = 0;
            (
                actor.authored_index,
                actor.class,
                actor.model,
                actor.action,
                actor.phase,
            )
        };
        mission.arena.pool.occupants[usize::from(holder_slot)] =
            Some(SourceOccupant::Authored(authored_index));
        let record = &mut mission.arena.slots[usize::from(holder_slot)];
        record.active = true;
        record.class = class;
        record.model = model;
        record.action = action;
        record.phase = phase;
        let context = FlightContext {
            spell_fire: Some(crate::SpellFireContext {
                holders: vec![SpellActivationHolder {
                    entity_index: holder_slot,
                    model: SPEED_SPELL_FAMILY,
                    active_value: 0,
                    activation_value: SPEED_SPELL_ACTIVATION_TICKS,
                    ..SpellActivationHolder::default()
                }],
                ..crate::SpellFireContext::default()
            }),
            speed_spell_holder: Some(SpellHolder {
                entity_index: holder_slot,
                active_value: 0,
            }),
            ..FlightContext::default()
        };
        let state = FlightState {
            entity_index: 152,
            target_speed: crate::PLAYER_MIN_SPEED,
            actual_speed: crate::PLAYER_MIN_SPEED,
            ..FlightState::default()
        };
        (mission, state, context)
    }

    fn arm_speed(mission: &mut Level1MissionState, context: &mut FlightContext, holder_slot: u16) {
        context
            .spell_fire
            .as_mut()
            .expect("spell context")
            .holders
            .iter_mut()
            .find(|holder| holder.entity_index == holder_slot)
            .expect("Speed holder")
            .active_value = SPEED_SPELL_ACTIVATION_TICKS.cast_signed();
        context
            .speed_spell_holder
            .as_mut()
            .expect("Speed projection")
            .active_value = SPEED_SPELL_ACTIVATION_TICKS.cast_signed();
        mission.capture_spell_holder_active_values(context);
    }

    // A holder above the player cursor sees same-turn activation. Its new
    // trail is also above the current cursor, so action 2 ages it once in
    // that same source turn.
    let (mut higher, mut higher_state, mut higher_context) = configured_case(200, 250);
    higher.begin_source_turn();
    arm_speed(&mut higher, &mut higher_context, 200);
    higher.dispatch_speed_holder_slot(200, &mut higher_state, &mut higher_context);
    higher.dispatch_source_slot(&FlatWorld, &higher_state, 200, false, false, None);
    assert_eq!(higher_state.target_speed, 240);
    assert_eq!(higher.speed_holder_active_value(), 300);
    assert_eq!(higher.speed_trails().len(), 1);
    assert_eq!(higher.speed_trails()[0].source_entity_index, 250);
    assert_eq!(higher.speed_trails()[0].life, SPEED_TRAIL_LIFE);
    assert_eq!(higher.arena.slots[250].phase, 250);
    higher.dispatch_source_slot(&FlatWorld, &higher_state, 250, false, false, None);
    assert_eq!(higher.speed_trails()[0].life, SPEED_TRAIL_LIFE - 1);
    assert_eq!(higher.arena.slots[250].phase, 251);
    higher.finish_source_turn(&higher_state);

    // A holder below the player cursor cannot observe this turn's player
    // activation. It begins next turn. Its slot-derived phase does not
    // reach the every-fourth gate until phase 104; the newly allocated
    // trail slot 50 has already passed and therefore remains at life 32
    // until the following turn.
    let (mut lower, mut lower_state, mut lower_context) = configured_case(100, 50);
    lower.begin_source_turn();
    lower.dispatch_speed_holder_slot(100, &mut lower_state, &mut lower_context);
    lower.dispatch_source_slot(&FlatWorld, &lower_state, 100, false, false, None);
    arm_speed(&mut lower, &mut lower_context, 100);
    lower.finish_source_turn(&lower_state);
    assert_eq!(lower_state.target_speed, crate::PLAYER_MIN_SPEED);
    assert_eq!(
        lower.speed_holder_active_value(),
        SPEED_SPELL_ACTIVATION_TICKS.cast_signed()
    );

    for expected_phase in [101_u8, 102, 103, 104] {
        lower.begin_source_turn();
        lower.dispatch_source_slot(&FlatWorld, &lower_state, 50, false, false, None);
        assert_eq!(
            lower
                .actors
                .iter()
                .find(|actor| actor.kind == Level1ActorKind::SpeedSpellJar)
                .expect("Speed holder")
                .phase,
            expected_phase
        );
        lower.dispatch_speed_holder_slot(100, &mut lower_state, &mut lower_context);
        lower.dispatch_source_slot(&FlatWorld, &lower_state, 100, false, false, None);
        lower.finish_source_turn(&lower_state);
    }
    assert_eq!(lower.speed_trails().len(), 1);
    assert_eq!(lower.speed_trails()[0].source_entity_index, 50);
    assert_eq!(lower.speed_trails()[0].life, SPEED_TRAIL_LIFE);
    assert_eq!(lower.arena.slots[50].phase, 50);

    lower.begin_source_turn();
    lower.dispatch_source_slot(&FlatWorld, &lower_state, 50, false, false, None);
    assert_eq!(lower.speed_trails()[0].life, SPEED_TRAIL_LIFE - 1);
    assert_eq!(lower.arena.slots[50].phase, 51);
}
