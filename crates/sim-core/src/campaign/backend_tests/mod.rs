#[path = "owner_bee_classes.rs"]
mod owner_bee_classes;
#[path = "owner_goat_properties.rs"]
mod owner_goat_properties;
#[path = "worm_replay_tests.rs"]
mod worm_replay_tests;
    use super::*;
    use crate::FlightWorld;
    use crate::campaign::state::{ResetReceipt, ResetState, encode_reset_v1};
    use crate::game_definition::{
        ARCHER_MAX_LIFE_CAPABILITY_ID, Access, ArtifactId, BEE_MAX_LIFE_CAPABILITY_ID,
        ChangeSetBuilder, DRAGON_MAX_LIFE_CAPABILITY_ID, FIREFLY_MAX_LIFE_CAPABILITY_ID,
        GOAT_MAX_LIFE_CAPABILITY_ID, GamePackage, IntegerParameter, OptionParameter,
        PresentationAssetSlot, PublicationFault, RequestedTiming, SKELETON_MAX_LIFE_CAPABILITY_ID,
        SemanticValue, TRADER_MAX_LIFE_CAPABILITY_ID, VILLAGER_MAX_LIFE_CAPABILITY_ID,
        WORM_MAX_LIFE_CAPABILITY_ID, WorkspaceStore,
    };
    use crate::game_session::{GameSession, SessionGuard};
    use crate::goat::{GoatBehaviorConfig, GoatStepEvent};
    use crate::level_definition::{
        ActivationGroupId, BuildingKind, CreatureKind, ItemKind, LevelEntityKind,
        LevelEntityParameterAccess, LevelEntityPositionAccess, LevelObjectiveConditionAccess,
        MechanicKind, ObjectiveCondition, SceneryKind, SpellKind, SwitchKind, TilePosition,
        supports_authorable_creature_placement,
    };
    use crate::native_world::FireballProjectileOrigin;
    use sim_definition::adapter::{
        build_level_definition, entity_definition, game_package, objective_definition,
        reissue_at_revision, with_level_definition, with_replacement,
    };
    use std::{
        collections::{BTreeMap, BTreeSet, VecDeque},
        path::PathBuf,
        sync::Arc,
        time::{SystemTime, UNIX_EPOCH},
    };

// Include domains into this module to preserve every existing test selector.
include!("fixtures.rs");
include!("player_lifecycle.rs");
include!("replay_preferences.rs");
include!("campaign_flow.rs");
include!("authoring_support.rs");
include!("semantic_content.rs");
include!("session_observations.rs");
include!("player_bindings.rs");
include!("fireball_and_firefly.rs");
include!("bee_combat.rs");
include!("castle_and_nyphur.rs");
include!("skeleton_combat.rs");
include!("dragon_damage.rs");
include!("dragon_recovery.rs");
include!("dragon_fireball.rs");
include!("guardian_replay.rs");
include!("dragon_navigation.rs");
include!("dragon_pursuit.rs");
include!("dragon_retreat.rs");
include!("dragon_observations.rs");
include!("castle_recharge.rs");
include!("bee_navigation.rs");
include!("guardian_and_bee_encounters.rs");
include!("spell_bindings.rs");
include!("trigger_bindings.rs");
include!("creature_placement.rs");
include!("building_bindings.rs");
include!("creature_health.rs");
include!("opening_economy.rs");
include!("world_placement.rs");
include!("secret_routes.rs");
include!("reward_factory.rs");
include!("objectives_and_journal.rs");

// In-flight combat helpers and tests stay here so local edits remain isolated.


    fn prepare_real_level_two_castle_recharge_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        let producer_snapshot = |session: &GameSession<Mc2CampaignBackend>, phase: &str| {
            let compatibility = session.backend().campaign.simulation();
            let feature = compatibility
                .mission()
                .authored_features()
                .iter()
                .find(|feature| feature.index == 11)
                .expect("the row-11 producer remains in the qualified package");
            let position = feature.world_position(0);
            let root = compatibility.entities().iter().find(|source| {
                source.class == 11
                    && source.model == 0
                    && source.position.x == position.x
                    && source.position.y == position.y
                    && source.source_id == feature.stage_tag.cast_unsigned()
            });
            let root_state = root.map(|source| {
                (
                    source.index,
                    source.active,
                    source.drawing_disabled(),
                    source.phase,
                    source.source_id,
                    i16::from_le_bytes(source.record_bytes()[88..90].try_into().unwrap()),
                    i16::from_le_bytes(source.record_bytes()[90..92].try_into().unwrap()),
                )
            });
            let mut owner_counts = BTreeMap::<(u16, u16, bool), usize>::new();
            let mut spheres = compatibility
                .world_objects()
                .spheres()
                .iter()
                .filter(|sphere| sphere.active && !sphere.pending_delete)
                .collect::<Vec<_>>();
            for sphere in &spheres {
                *owner_counts
                    .entry((
                        sphere.owner_entity_index,
                        sphere.player_entity_index,
                        sphere.vertical_velocity == 0,
                    ))
                    .or_default() += 1;
            }
            spheres.sort_by_key(|sphere| {
                crate::distance_3d_wrapped(compatibility.state.position, sphere.position)
            });
            let nearest = spheres
                .iter()
                .take(6)
                .map(|sphere| {
                    (
                        sphere.source_entity_index,
                        sphere.position,
                        sphere.vertical_velocity,
                        sphere.owner_entity_index,
                        sphere.player_entity_index,
                        sphere.assigned_carrier_id,
                        sphere.assigned_defender_slot,
                        sphere.control_flags,
                    )
                })
                .collect::<Vec<_>>();
            format!(
                "{phase}: tick={} player={:?} root={root_state:?} sphere_owner_settled_counts={owner_counts:?} nearest={nearest:?}",
                session.identity().tick,
                compatibility.state.position
            )
        };
        let mut producer_trace = vec![producer_snapshot(session, "before_castle")];
        let (player_slot, switch_position) = build_real_level_two_castle_for_test(session);
        producer_trace.push(producer_snapshot(session, "after_castle_recharge"));
        // The initial public waypoints may already have consumed row 11.
        // Preserve its remaining neutral opportunities instead of spending
        // rival turns returning to a trigger that cannot produce them again.
        let neutral_opportunity = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| {
                sphere.active
                    && !sphere.pending_delete
                    && sphere.owner_entity_index == 0
                    && sphere.player_entity_index == 0
            });
        if !neutral_opportunity {
            fly_real_castle_charge_leg_for_test(session, switch_position, false);
        }
        producer_trace.push(producer_snapshot(
            session,
            "after_producer_or_neutral_choice",
        ));
        for _ in 0..8 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .any(|sphere| {
                    sphere.active
                        && !sphere.pending_delete
                        && sphere.owner_entity_index == 0
                        && sphere.player_entity_index == 0
                })
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        // Selecting a spell advances the real world by one turn. Do that
        // before checking the live sphere rather than invalidating a valid
        // settled observation immediately before choosing it.
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.possession").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        for turn in 0..128 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .any(|sphere| {
                    sphere.active
                        && !sphere.pending_delete
                        && sphere.owner_entity_index == 0
                        && sphere.player_entity_index == 0
                        && sphere.vertical_velocity == 0
                })
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
            if matches!(turn, 0 | 7 | 31 | 63 | 127) {
                producer_trace.push(producer_snapshot(
                    session,
                    &format!("settlement_wait_{}", turn + 1),
                ));
            }
        }
        let (sphere, generation, event_start) = {
            let compatibility = session.backend().campaign.simulation();
            let sphere = *compatibility
                .world_objects()
                .spheres()
                .iter()
                .filter(|sphere| {
                    sphere.active
                        && !sphere.pending_delete
                        && sphere.owner_entity_index == 0
                        && sphere.player_entity_index == 0
                        && sphere.vertical_velocity == 0
                })
                .min_by_key(|sphere| {
                    crate::distance_3d_wrapped(compatibility.state.position, sphere.position)
                })
                .unwrap_or_else(|| panic!("the row-11 production route exposes a settled neutral mana sphere: {producer_trace:#?}"));
            (
                sphere,
                compatibility
                    .world_objects()
                    .slot_generation(sphere.source_entity_index),
                compatibility.world_objects().events().len(),
            )
        };
        fly_real_castle_charge_leg_for_test(session, sphere.position, false);
        let mut forecast = session.backend().campaign.clone();
        forecast.step_with_tuning(
            campaign_player_command(&GameCommand::default()),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let compatibility = forecast.simulation();
        assert_eq!(
            compatibility
                .world_objects()
                .slot_generation(sphere.source_entity_index),
            generation
        );
        let target_top = compatibility
            .possession_guidance_target_top_for_test(sphere.source_entity_index)
            .expect("ordinary approach retains the exact neutral sphere guidance top");
        let state = compatibility.state;
        let mut launch_position = state.position;
        crate::move_entity(&mut launch_position, state.yaw.wrapping_sub(512), 0, 256);
        if compatibility
            .canonical_terrain()
            .ground_height(launch_position)
            > launch_position.z
        {
            launch_position = state.position;
        }
        launch_position.z = launch_position.z.wrapping_add(state.entity_fov);
        let (yaw, pitch) =
            crate::combat::projectile::projectile_guidance_angles(launch_position, target_top);
        assert_real_level_two_spell_cost_ready_for_test(session, 1);
        session
            .step(
                guard(session),
                GameCommand {
                    cast_selected: true,
                    look_yaw: yaw.wrapping_sub(state.yaw),
                    look_pitch: pitch.wrapping_sub(state.display_pitch),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut saw_projectile = false;
        let mut saw_effect = false;
        let mut saw_claim = false;
        for _ in 0..32 {
            let economy = session.backend().campaign.simulation().world_objects();
            saw_projectile |= !economy.possession_projectiles().is_empty();
            saw_effect |= !economy.possession_effects().is_empty();
            saw_claim |= economy.events()[event_start..].iter().any(|event| matches!(event,
                    crate::native_world::EconomyEvent::ManaSphereClaimed { sphere_id, owner_entity_index }
                        if *sphere_id == sphere.id && *owner_entity_index == player_slot));
            if saw_claim {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        assert!(
            saw_projectile && saw_effect && saw_claim,
            "real Possession must deliver its flyer, effect and exact mana claim before Castle collection"
        );
        for _ in 0..32 {
            let economy = session.backend().campaign.simulation().world_objects();
            if economy.possession_projectiles().is_empty()
                && economy.possession_effects().is_empty()
            {
                break;
            }
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let claimed_mana = {
            let economy = session.backend().campaign.simulation().world_objects();
            assert!(
                economy.possession_projectiles().is_empty()
                    && economy.possession_effects().is_empty()
            );
            assert_eq!(
                economy.slot_generation(sphere.source_entity_index),
                generation
            );
            let claimed = economy
                .spheres()
                .iter()
                .find(|current| {
                    current.source_entity_index == sphere.source_entity_index
                        && current.active
                        && !current.pending_delete
                })
                .expect("the exact claimed sphere remains before Castle collection");
            assert_eq!(
                (claimed.owner_entity_index, claimed.player_entity_index),
                (player_slot, player_slot)
            );
            claimed.mana
        };
        await_real_castle_sphere_deposit_for_test(
            session,
            sphere.source_entity_index,
            0,
            claimed_mana,
            event_start,
        );
        recharge_real_level_two_castle_mana_for_test(session);
        assert!(
            session
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .player_entity()
                .max_mana
                > 1_000,
            "the claimed/collected mana must expand the reset player's capacity through the source owner census"
        );
        session
            .step(
                guard(session),
                GameCommand {
                    select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                    ..GameCommand::default()
                },
            )
            .unwrap();
    }

    // Mirror the ordinary backend transaction around each speculative source
    // step. In particular the HUD tail is source state, not presentation-only.
    // This helper is limited to the movement/Fireball inputs used below.
    fn step_nyphur_forecast_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        campaign: &mut CampaignSession,
        command: &GameCommand,
    ) -> Vec<crate::StepEvidence> {
        let backend = session.backend();
        assert!(backend.pending_palette_brightness.is_none());
        assert!(!command.surrender_player && command.abandon_action.is_none());
        let hud = backend.pending_hud_top_bar.or(backend.hud_admission);
        let player_command = backend.campaign_player_command(command).unwrap();
        campaign.simulation_mut().configure_source_hud_tail(hud.is_some(), hud.is_none());
        let objective = source_objective_input_admitted(campaign.simulation(), command.show_objective);
        campaign.simulation_mut().apply_objective_input(objective);
        campaign.simulation_mut().advance_elapsed_centiseconds(command.elapsed_centiseconds);
        let speed = campaign.simulation().source_speed_index();
        let evidence = campaign.step_with_tuning(player_command, speed, backend.flight_binding.tuning());
        campaign.simulation_mut().finish_source_menu_action(None, false);
        if let Some(top_bar) = hud {
            campaign.simulation_mut().finish_source_hud_frame(top_bar);
        }
        evidence
    }

    fn nyphur_public_fireball_forecast_hits_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        cast: &GameCommand,
    ) -> bool {
        // Keep diagnosis bounded even when a pursuit tries thousands of
        // hypothetical aim points. These are forecasts, not player shots.
        static TRACED_FORECASTS: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        let trace = std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some()
            && TRACED_FORECASTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 3;
        const NYPHUR_SLOT: u16 = 112;
        let compatibility = session.backend().campaign.simulation();
        let generation = compatibility.world_objects().slot_generation(NYPHUR_SLOT);
        let player = compatibility.state.entity_index;
        let holders = compatibility
            .shared_spells()
            .local_player()
            .enabled_spell_holders;
        let projectiles_before = compatibility
            .world_objects()
            .fireball_projectiles()
            .iter()
            .map(|projectile| {
                (
                    projectile.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(projectile.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let impacts_before = compatibility
            .world_objects()
            .model17_spawned_children()
            .iter()
            .map(|impact| {
                (
                    impact.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(impact.source_entity_index),
                )
            })
            .collect::<BTreeSet<_>>();
        let mut forecast = session.backend().campaign.clone();
        let mut projectile = None;
        let mut saw_impact = false;
        let mut expected_damage = None;
        // Exactly the actual consumer's cast state and eleven following
        // ordinary visits: a hit beyond its12 observations is not admitted.
        for visit in 0..12 {
            let before_step = forecast
                .simulation()
                .nyphur_common_upkeep()
                .expect("the qualified Nyphur upkeep carrier remains addressable");
            crate::native_world::start_fireball_terminal_trace();
            crate::native_world::area_damage::start_fireball_launch_trace();
            let command = if visit == 0 { cast.clone() } else { GameCommand::default() };
            let evidence = step_nyphur_forecast_for_test(session, &mut forecast, &command);
            let terminal = crate::native_world::take_fireball_terminal_trace();
            let births = crate::native_world::area_damage::take_fireball_impact_birth_trace();
            let _ = crate::native_world::area_damage::take_fireball_launch_trace();
            let after = forecast.simulation();
            if trace {
                let source = &after.entities()[usize::from(NYPHUR_SLOT)];
                let new_projectiles = after.world_objects().fireball_projectiles().iter().filter(|p| {
                    p.owner_entity_index == player && !projectiles_before.contains(&(
                        p.source_entity_index,
                        after.world_objects().slot_generation(p.source_entity_index),
                    ))
                }).map(|p| (p.source_entity_index, p.position)).collect::<Vec<_>>();
                let raw = source.record_bytes();
                let damage = i32::from_le_bytes(raw[98..102].try_into().unwrap());
                let attacker = u16::from_le_bytes(raw[102..104].try_into().unwrap());
                eprintln!("NYPHUR_FORECAST tick={} visit={visit} player={:?} target={:?} mana={} projectiles={new_projectiles:?} impacts={} damage={damage} attacker={attacker} terminal={terminal:?} movement={evidence:?} holders_changed={} errors={}",
                    session.identity().tick, after.state.position, source.position,
                    after.shared_spells().player_mana(),
                    after.world_objects().model17_spawned_children().iter().filter(|impact| !impacts_before.contains(&(impact.source_entity_index, after.world_objects().slot_generation(impact.source_entity_index)))).count(),
                    after.shared_spells().local_player().enabled_spell_holders != holders,
                    forecast.events().iter().any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })));
            }
            if after.shared_spells().player_entity().life < 0
                || after.shared_spells().local_player().enabled_spell_holders != holders
                || forecast.events().iter().any(|event| {
                    matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                })
                || evidence.iter().any(|step| {
                    matches!(
                        step.movement_resolution,
                        "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                    )
                })
                || after.world_objects().slot_generation(NYPHUR_SLOT) != generation
            {
                return false;
            }
            projectile = projectile.or_else(|| {
                after
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .find(|projectile| {
                        projectile.owner_entity_index == player
                            && projectile.source_subspell_index
                                == crate::spells::fireball::FIREBALL_PAYLOAD as u16
                            && !projectiles_before.contains(&(
                                projectile.source_entity_index,
                                after
                                    .world_objects()
                                    .slot_generation(projectile.source_entity_index),
                            ))
                    })
                    .map(|projectile| {
                        (
                            projectile.source_entity_index,
                            after
                                .world_objects()
                                .slot_generation(projectile.source_entity_index),
                        )
                    })
            });
            saw_impact |= projectile.is_some_and(|projectile| terminal.iter().any(|receipt| {
                (receipt.projectile.source_slot, receipt.projectile.generation) == projectile
                    && receipt.owner == player
                    && receipt.collision_target == Some(NYPHUR_SLOT)
                    && receipt.target_handle.is_some_and(|target|
                        target.source_slot == NYPHUR_SLOT && target.generation == generation)
                    && receipt.impact.is_some_and(|impact| births.contains(&(
                        impact.source_slot, impact.generation, projectile.0, projectile.1, player)))
            }));
            let source = &after.entities()[usize::from(NYPHUR_SLOT)];
            if !source.active || source.class != 3 || source.model != 1 {
                return false;
            }
            let raw = source.record_bytes();
            let damage = i32::from_le_bytes(raw[98..102].try_into().unwrap());
            let pending_attacker = u16::from_le_bytes(raw[102..104].try_into().unwrap());
            let upkeep = after.nyphur_common_upkeep().unwrap();
            if saw_impact {
                if let Some(consumed_life) = nyphur_public_consumed_fireball_life_for_test(
                    source,
                    &before_step,
                    &upkeep,
                    player,
                ) {
                    // The previous upkeep owns both ordinary and lethal
                    // consumption. Death retains the source damage owner.
                    return expected_damage.is_none_or(|life| life == consumed_life);
                }
            }
            if damage == 250 && pending_attacker == player {
                if source.control_flags & (0x0000_4000 | 0x0040_0000) != 0 {
                    return false;
                }
                expected_damage = Some(nyphur_fireball_damage_life_for_test(&upkeep));
            }
        }
        false
    }

    fn forecast_public_mobile_aim_at_real_nyphur_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        movement: &GameCommand,
    ) -> Option<GameCommand> {
        const NYPHUR_SLOT: u16 = 112;
        let compatibility = session.backend().campaign.simulation();
        let generation = compatibility.world_objects().slot_generation(NYPHUR_SLOT);
        // The ordinary player callback moves the parent before the later
        // holder callback constructs the hand launch. A4 offsets also add to
        // this next yaw/display pitch, rather than the pre-command pose.
        let mut motion = session.backend().campaign.clone();
        let evidence = step_nyphur_forecast_for_test(session, &mut motion, movement);
        let state = motion.simulation().state;
        let parent_position = evidence.first()?.committed;
        let mut launch = parent_position;
        // The left-hand constructor consumes the raw parent's yaw before A4
        // applies public look offsets. Preserve its actual source ground gate.
        crate::move_entity(&mut launch, state.yaw.wrapping_sub(512), 0, 256);
        if crate::FlightWorld::ground_height(compatibility.canonical_terrain(), launch) > launch.z {
            launch = parent_position;
        }
        launch.z = launch.z.wrapping_add(state.entity_fov);
        let mut tried = BTreeSet::new();
        for visit in 0..12 {
            if visit != 0 {
                step_nyphur_forecast_for_test(session, &mut motion, &GameCommand::default());
            }
            let future = motion.simulation();
            let target = &future.entities()[usize::from(NYPHUR_SLOT)];
            if !target.active
                || target.class != 3
                || target.model != 1
                || future.world_objects().slot_generation(NYPHUR_SLOT) != generation
            {
                return None;
            }
            let collision = target.collision_target();
            let target_position = crate::Position {
                z: target
                    .position
                    .z
                    .wrapping_add(collision.collision_vertical_offset)
                    .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET),
                ..target.position
            };
            let (yaw, pitch) =
                crate::combat::projectile::projectile_guidance_angles(launch, target_position);
            let look = (
                yaw.wrapping_sub(state.yaw),
                pitch.wrapping_sub(state.display_pitch),
            );
            let cast = GameCommand {
                select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                cast_selected: true,
                look_yaw: look.0,
                look_pitch: look.1,
                ..movement.clone()
            };
            if tried.insert(look) && nyphur_public_fireball_forecast_hits_for_test(session, &cast) {
                return Some(cast);
            }
        }
        None
    }

    fn aim_public_player_at_real_nyphur_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> (i16, i16) {
        const NYPHUR_SLOT: u16 = 112;
        for _ in 0..1_280 {
            let compatibility = session.backend().campaign.simulation();
            let target = compatibility
                .entities()
                .get(usize::from(NYPHUR_SLOT))
                .filter(|source| source.active && source.class == 3 && source.model == 1)
                .expect("real package Nyphur remains live during public approach");
            let state = compatibility.state;
            let close = crate::distance_3d_wrapped(state.position, target.position) <= 2_048;
            if close
                && state.target_speed == 0
                && state.actual_speed == 0
                && state.roll_accumulator == 0
                && state.pitch_accumulator == 0
            {
                if let Some(look) = forecast_public_player_aim_at_real_nyphur_for_test(session) {
                    return look;
                }
            }
            // A moving rival can outrun a flyer launched at the old2048
            // boundary. Approach more closely through the same ordinary
            // controller when no cast meets the unchanged12-visit gate.
            let braking =
                close && crate::distance_3d_wrapped(state.position, target.position) <= 1_024;
            let desired = crate::heading_for_positions(state.position, target.position) as i16;
            let mut command = level_three_source_safe_flight_command(state, desired, braking);
            command.pitch_axis = if braking {
                let feedback = if state.pitch_accumulator > 0 {
                    (-3 * i32::from(state.pitch_accumulator) - 1) / 2
                } else if state.pitch_accumulator < 0 {
                    (-3 * i32::from(state.pitch_accumulator) + 1) / 2
                } else {
                    0
                };
                feedback.clamp(-127, 127) as i8
            } else if i32::from(target.position.z) > i32::from(state.position.z) + 512 {
                -127
            } else if i32::from(target.position.z) < i32::from(state.position.z) - 512 {
                127
            } else {
                0
            };
            if braking && state.target_speed == 0 && state.actual_speed == 0 {
                // Neutral roll must settle too; no aim/pose setter bypasses
                // the source flight callback before the cast.
                command.roll_axis = (-i32::from(state.roll_accumulator) * 2).clamp(-127, 127) as i8;
            }
            let holders = compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders;
            let mut predicted = session.backend().campaign.clone();
            let evidence = step_nyphur_forecast_for_test(session, &mut predicted, &command);
            assert!(predicted.simulation().shared_spells().player_entity().life >= 0);
            assert_eq!(
                predicted
                    .simulation()
                    .shared_spells()
                    .local_player()
                    .enabled_spell_holders,
                holders
            );
            assert!(
                !predicted.events().iter().any(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                ))
            );
            assert!(evidence.iter().all(|step| !matches!(
                step.movement_resolution,
                "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
            )));
            let hash = predicted.state_hash();
            session.step(guard(session), command).unwrap();
            assert_eq!(session.backend().campaign.state_hash(), hash);
        }
        let compatibility = session.backend().campaign.simulation();
        panic!(
            "ordinary public Nyphur approach/aim found no source250 firing solution within1280 turns: player={:?}, rival={:?}, upkeep={:?}, holders={:?}",
            compatibility.state,
            compatibility.entities()[usize::from(NYPHUR_SLOT)],
            compatibility.nyphur_common_upkeep(),
            compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders,
        );
    }

    fn mobile_public_fireball_at_real_nyphur_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) -> GameCommand {
        for approach_turn in 0..1_280 {
            let compatibility = session.backend().campaign.simulation();
            let target = compatibility.entities()[112].clone();
            assert!(target.active && target.class == 3 && target.model == 1);
            if approach_turn % 128 == 0 && std::env::var_os("MC_ROUTE_NYPHUR_TRACE").is_some() {
                eprintln!("NYPHUR_APPROACH turn={approach_turn} tick={} player={:?} target={:?} distance={}",
                    session.identity().tick, compatibility.state, target.position,
                    crate::distance_3d_wrapped(compatibility.state.position, target.position));
            }
            let command = source_public_creature_pursuit_command_for_test(session, target.position);
            if crate::distance_3d_wrapped(compatibility.state.position, target.position) <= 2_048 {
                if let Some(cast) =
                    forecast_public_mobile_aim_at_real_nyphur_for_test(session, &command)
                {
                    return cast;
                }
            }
            let holders = compatibility
                .shared_spells()
                .local_player()
                .enabled_spell_holders;
            let generation = compatibility.world_objects().slot_generation(112);
            let mut predicted = session.backend().campaign.clone();
            let evidence = step_nyphur_forecast_for_test(session, &mut predicted, &command);
            let after = predicted.simulation();
            assert!(after.shared_spells().player_entity().life >= 0);
            let after_holders = after.shared_spells().local_player().enabled_spell_holders;
            for (family, (&before, &current)) in holders.iter().zip(&after_holders).enumerate() {
                if before == current {
                    continue;
                }
                // Ordinary pursuit can cross a real Level 2 pickup. Require
                // the source acquisition receipt for every changed holder;
                // the live state must still match this full forecast below.
                assert!(predicted.events().iter().any(|event| matches!(event,
                    Mc2DispatchEvent::SpellAcquisition {
                        source_slot, family: acquired_family, result: Some(result), ..
                    } if usize::from(*acquired_family) == family
                        && *source_slot == current
                        && result.source_slot == current
                        && usize::from(result.family) == family
                        && result.parent_entity_index == after.state.entity_index
                )), "holder family {family} changed {before}->{current} without its source acquisition: events={:?}", predicted.events());
            }
            assert_eq!(after.world_objects().slot_generation(112), generation);
            assert!(
                !predicted.events().iter().any(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                ))
            );
            assert!(
                evidence.iter().all(|step| !matches!(
                    step.movement_resolution,
                    "skipped" | "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                )),
                "source-safe moving Nyphur pursuit: command={command:?}, player={:?}, rival={target:?}, evidence={evidence:?}",
                compatibility.state
            );
            let hash = predicted.state_hash();
            session.step(guard(session), command).unwrap();
            assert_eq!(session.backend().campaign.state_hash(), hash);
        }
        let compatibility = session.backend().campaign.simulation();
        panic!(
            "ordinary mobile Nyphur approach/aim found no source250 firing solution within1280 turns: tick={}, player={:?}, rival={:?}, upkeep={:?}",
            session.identity().tick,
            compatibility.state,
            compatibility.entities()[112],
            compatibility.nyphur_common_upkeep(),
        );
    }

    fn continue_real_level_two_plague_with_history_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        history: Option<LevelTwoBeeReplayObservationsForTest>,
    ) {
        let mut session = session;
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            session.backend().campaign.definition().identity,
            CampaignSelection::LEVEL2
        );
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 1, 2, 1],
            "the replay suffix requires the real completed waypoints and banished rival"
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            3
        );
        assert_eq!(
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .as_ref()
                .map(SemanticId::as_str),
            Some("objective.clear.plague_bees")
        );
        let progress_id = |session: &GameSession<Mc2CampaignBackend>| {
            session
                .snapshot()
                .value
                .objective_progress
                .current_objective
                .map(|id| id.as_str().to_owned())
        };
        const PLAGUE_BEE_ROWS: [u16; 6] = [229, 230, 231, 236, 237, 257];
        let mut reclaimed_rows = BTreeSet::new();
        let mut retired_rows = BTreeSet::new();
        let mut terminal_rows = BTreeSet::new();
        let mut hit_casts = 0_usize;
        let mut missed_casts = 0_usize;
        let mut recipient_hits = 0_usize;
        if let Some(history) = &history {
            assert_eq!(history.groups, BTreeSet::from([17, 21]));
            assert_eq!(
                history.occurrences.keys().copied().collect::<BTreeSet<_>>(),
                BTreeSet::from(PLAGUE_BEE_ROWS),
                "resume retains all six actual production constructors, not only surviving rows"
            );
            let economy = session.backend().campaign.simulation().world_objects();
            for (&row, proof) in &history.occurrences {
                let current = economy
                    .bee_creatures()
                    .iter()
                    .find(|bee| bee.authored_index() == Some(row));
                if proof.reclaimed {
                    assert!(current.is_none());
                    assert!(proof.lethal && proof.life < 0 && proof.player_hits > 0);
                    assert!(
                        proof
                            .mana_sequence
                            .zip(proof.burst_sequence)
                            .is_some_and(|(mana, burst)| mana < burst)
                    );
                    reclaimed_rows.insert(row);
                    retired_rows.insert(row);
                    terminal_rows.insert(row);
                } else {
                    let current = current
                        .expect("an unreclaimed original Bee remains physically addressable");
                    assert_eq!(current.source_entity_index, proof.born.source_entity_index);
                    assert_eq!(
                        economy.slot_generation(current.source_entity_index),
                        proof.generation
                    );
                    if proof.lethal {
                        assert!(current.life < 0 && matches!(current.action, 20 | 21));
                        retired_rows.insert(row);
                        terminal_rows.insert(row);
                    } else {
                        assert_eq!(current.life, proof.life);
                    }
                }
                hit_casts += proof.player_hits;
                recipient_hits += proof.player_hits;
            }
            eprintln!(
                "verified L2 Bee continuation: tick={} real_births={} prior_player_250_hits={recipient_hits} retired={retired_rows:?} reclaimed={reclaimed_rows:?}",
                session.identity().tick,
                history.occurrences.len()
            );
        } else {
            for _ in 0..4 {
                let bee_rows = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .filter_map(|bee| bee.authored_index())
                    .filter(|row| PLAGUE_BEE_ROWS.contains(row))
                    .collect::<BTreeSet<_>>();
                if bee_rows == BTreeSet::from(PLAGUE_BEE_ROWS) {
                    break;
                }
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
            }
            let compatibility = session.backend().campaign.simulation();
            assert_eq!(
                compatibility
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .filter_map(|bee| bee.authored_index())
                    .filter(|row| PLAGUE_BEE_ROWS.contains(row))
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from(PLAGUE_BEE_ROWS),
                "the ordinary row-206/group-17 producer materializes exactly the package plague Bees"
            );
            // Construction precedes the stopped checkpoint. Its source emission
            // belongs to the canonical replay-verified journal, not only the last
            // visit's compatibility slice, which subsequent flight replaces.
            assert!(compatibility.effect_journal().records().iter().any(|record| matches!(
            &record.effect,
            CampaignEffect::Dispatch(crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                group: 17,
                authored_indices,
                ..
            }) if authored_indices.as_ref() == [208, 236, 237, 257]
        )));
            assert!(compatibility.effect_journal().records().iter().any(|record| matches!(
            &record.effect,
            CampaignEffect::Dispatch(crate::native_world::Mc2DispatchEvent::AuthoredGroupActivated {
                group: 21,
                authored_indices,
                ..
            }) if authored_indices.as_ref() == [229, 230, 231]
        )));
        }
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 1, 2, 1],
            "materializing the two production plague groups must not complete their absence objective"
        );

        for _ in 0..64 {
            let state = session.backend().campaign.simulation().state;
            if state.target_speed == 0 && state.actual_speed == 0 {
                break;
            }
            let longitudinal = if state.target_speed > 0 {
                LongitudinalControl::Decelerate
            } else if state.target_speed < 0 {
                LongitudinalControl::Accelerate
            } else {
                LongitudinalControl::Coast
            };
            session
                .step(
                    guard(&session),
                    GameCommand {
                        longitudinal,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        }
        let stopped = session.backend().campaign.simulation().state;
        assert_eq!(
            (stopped.target_speed, stopped.actual_speed),
            (0, 0),
            "ordinary flight input stops before source-qualified Bee casting"
        );

        const ALL_PACKAGE_BEE_ROWS: [u16; 12] =
            [210, 211, 212, 229, 230, 231, 236, 237, 257, 307, 308, 312];

        // Both packages use the same guarded public Bee flight/cast
        // controller. Production owns motion, class-9 construction, class-10
        // impact, target selection, and each exact-generation damage mailbox.
        if history.is_none() {
            capture_real_level_two_pre_plague_checkpoint_for_test(session);
            recharge_real_level_two_castle_mana_for_test(&mut session);
            heal_real_level_two_owned_castle_player_for_test(&mut session);
            let first_lives_before = {
                let economy = session.backend().campaign.simulation().world_objects();
                economy
                    .bee_creatures()
                    .iter()
                    .filter_map(|bee| {
                        bee.authored_index().map(|row| {
                            (
                                row,
                                (
                                    bee.source_entity_index,
                                    economy.slot_generation(bee.source_entity_index),
                                    bee.life,
                                ),
                            )
                        })
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            assert!(
                first_lives_before.contains_key(&PLAGUE_BEE_ROWS[0]),
                "the requested approach Bee remains addressable before public flight"
            );
            let first_receipts = fire_public_bee_exchange_for_test(
                &mut session,
                PLAGUE_BEE_ROWS[0],
                &mut terminal_rows,
            );
            assert_eq!(first_receipts.len(), 1);
            let first_receipt = &first_receipts[0];
            // The requested row guides public flight, not the projectile's source
            // acquisition/overlap consumer. Pin the actual current plague recipient
            // and preserve the one-hit plus every other carrier's unchanged-life gate.
            assert!(PLAGUE_BEE_ROWS.contains(&first_receipt.authored_index));
            let &(first_slot, first_generation, first_life_before) = first_lives_before
                .get(&first_receipt.authored_index)
                .expect("the actual first recipient belongs to the pre-exchange source census");
            assert_eq!(first_receipt.source_slot, first_slot);
            assert_eq!(first_receipt.generation, first_generation);
            assert_eq!(
                first_receipt.generation,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .slot_generation(first_slot),
            );
            assert_eq!(first_receipt.life_before, first_life_before);
            assert_eq!(
                first_receipt.life_after,
                first_life_before.wrapping_sub(250)
            );
            let economy = session.backend().campaign.simulation().world_objects();
            for (row, (slot, generation, life)) in first_lives_before {
                let current = economy
                    .bee_creatures()
                    .iter()
                    .find(|bee| bee.authored_index() == Some(row))
                    .expect("every preexisting Bee remains addressable after the first exchange");
                assert_eq!(current.source_entity_index, slot);
                assert_eq!(economy.slot_generation(slot), generation);
                let expected_life = if row == first_receipt.authored_index {
                    life.wrapping_sub(250)
                } else {
                    life
                };
                assert_eq!(
                    current.life, expected_life,
                    "only the actual source-qualified first recipient changes life: row={row}"
                );
            }

            hit_casts = 1;
            recipient_hits = 1;
        }

        // Subsequent exchanges use the same public controller as the first.
        // Real class-10 overlap chooses current package recipients; ordinary
        // callbacks retain damage, death, hide, reclaim and objective timing.
        for _ in 0..ALL_PACKAGE_BEE_ROWS.len() {
            if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[2]
                == 2
            {
                break;
            }
            let mut next_bee = None;
            for _ in 0..4 {
                next_bee = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
                    .filter_map(|bee| {
                        bee.authored_index()
                            .filter(|row| ALL_PACKAGE_BEE_ROWS.contains(row))
                    })
                    .min();
                if next_bee.is_some()
                    || session.backend().campaign.simulation().runtime().objectives[0]
                        .stage_selectors[2]
                        == 2
                {
                    break;
                }
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
            }
            if next_bee.is_none() && BTreeSet::from(PLAGUE_BEE_ROWS).is_subset(&retired_rows) {
                // The final Bee can be physically reclaimed before the
                // following objective-service pass observes the empty
                // package census.  Advance only that established death-tail
                // bound, checking the selector before every ordinary step so
                // the next objective stage cannot be consumed here.
                for _ in 0..24 {
                    if session.backend().campaign.simulation().runtime().objectives[0]
                        .stage_selectors[2]
                        == 2
                    {
                        break;
                    }
                    next_bee = session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .bee_creatures()
                        .iter()
                        .filter(|bee| bee.active && bee.drawing_enabled && bee.life >= 0)
                        .filter_map(|bee| {
                            bee.authored_index()
                                .filter(|row| ALL_PACKAGE_BEE_ROWS.contains(row))
                        })
                        .min();
                    if next_bee.is_some() {
                        break;
                    }
                    session
                        .step(guard(&session), GameCommand::default())
                        .unwrap();
                }
                if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                    [2]
                    == 2
                {
                    break;
                }
            }
            let Some(authored_index) = next_bee else {
                break;
            };
            assert!(ALL_PACKAGE_BEE_ROWS.contains(&authored_index));
            for _pulse in 0..16 {
                recharge_real_level_two_castle_mana_for_test(&mut session);
                heal_real_level_two_owned_castle_player_for_test(&mut session);
                let receipts = fire_public_bee_exchange_for_test(
                    &mut session,
                    authored_index,
                    &mut terminal_rows,
                );
                if receipts.is_empty() {
                    missed_casts += 1;
                } else {
                    hit_casts += 1;
                    recipient_hits += receipts.len();
                }
                for receipt in receipts {
                    assert!(ALL_PACKAGE_BEE_ROWS.contains(&receipt.authored_index));
                    assert_eq!(receipt.life_after, receipt.life_before.wrapping_sub(250));
                    if receipt.life_after < 0 {
                        terminal_rows.insert(receipt.authored_index);
                        retired_rows.insert(receipt.authored_index);
                    }
                }
                let requested_is_current = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .any(|bee| {
                        bee.authored_index() == Some(authored_index)
                            && bee.active
                            && bee.drawing_enabled
                            && bee.life >= 0
                    });
                if terminal_rows.contains(&authored_index) || !requested_is_current {
                    break;
                }
                if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                    [2]
                    == 2
                {
                    break;
                }
            }
            let census = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter_map(|bee| {
                    bee.authored_index()
                        .filter(|row| ALL_PACKAGE_BEE_ROWS.contains(row))
                        .map(|row| {
                            (
                                row,
                                bee.source_entity_index,
                                bee.life,
                                bee.action,
                                bee.active,
                                bee.drawing_enabled,
                            )
                        })
                })
                .collect::<Vec<_>>();
            let requested_is_current = census.iter().any(
                |&(row, _source_slot, life, _action, active, drawing_enabled)| {
                    row == authored_index && active && drawing_enabled && life >= 0
                },
            );
            assert!(
                terminal_rows.contains(&authored_index) || !requested_is_current,
                "source-guided public casts exhausted the existing 16-attempt budget while Bee {authored_index} remained current: hit_casts={hit_casts}, missed_casts={missed_casts}, recipient_hits={recipient_hits}, census={census:?}"
            );
            if !requested_is_current {
                retired_rows.insert(authored_index);
            }

            let mut objective_completed = false;
            // The objective census excludes negative-life Bees before their
            // action-21 byte-0x3E phase reaches zero modulo eight. Continue
            // this same bounded ordinary cleanup through sphere/burst output,
            // hide and following-pass reclaim even if the objective completed.
            for _ in 0..24 {
                if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                    [2]
                    == 2
                {
                    objective_completed = true;
                }
                if session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .bee_creatures()
                    .iter()
                    .all(|bee| {
                        if objective_completed {
                            // An incidental lethal recipient can lag the
                            // requested Bee's death phase. The completed
                            // absence census does not imply physical reclaim.
                            !bee.authored_index()
                                .is_some_and(|row| ALL_PACKAGE_BEE_ROWS.contains(&row))
                        } else {
                            bee.authored_index() != Some(authored_index)
                        }
                    })
                {
                    break;
                }
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
            }
            let current = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(authored_index))
                .copied();
            if objective_completed {
                assert!(
                    current.is_none_or(|bee| !bee.active || !bee.drawing_enabled),
                    "the final plague Bee is absent from the live census at objective completion: {current:?}"
                );
            } else {
                assert!(
                    current.is_none(),
                    "plague Bee {authored_index} reaches following-pass reclaim: {current:?}"
                );
                reclaimed_rows.insert(authored_index);
            }
        }

        assert!(
            BTreeSet::from(PLAGUE_BEE_ROWS).is_subset(&retired_rows),
            "all six production plague Bees retire from the authoritative live census through ordinary combat/death: retired={retired_rows:?}, terminal={terminal_rows:?}"
        );
        assert!(
            BTreeSet::from([229, 230, 231, 236, 237]).is_subset(&reclaimed_rows),
            "the first five production plague Bees reach following-pass physical reclaim"
        );
        let compatibility = session.backend().campaign.simulation();
        let live_bee_rows = compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .filter(|bee| bee.active && bee.drawing_enabled)
            .filter_map(|bee| bee.authored_index())
            .collect::<BTreeSet<_>>();
        assert!(
            BTreeSet::from(ALL_PACKAGE_BEE_ROWS).is_disjoint(&live_bee_rows),
            "all package Bee death tails must hide/reclaim within the existing24-turn cleanup: retained={:?}",
            compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .filter(|bee| bee
                    .authored_index()
                    .is_some_and(|row| ALL_PACKAGE_BEE_ROWS.contains(&row)))
                .map(|bee| (
                    bee.authored_index(),
                    bee.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(bee.source_entity_index),
                    bee.life,
                    bee.action,
                    bee.source_byte_3e,
                    bee.active,
                    bee.drawing_enabled,
                    bee.pending_damage,
                    bee.pending_attacker_entity_index
                ))
                .collect::<Vec<_>>(),
        );
        assert!(
            !compatibility.campaign_building_objective_targets(4).is_empty(),
            "the standing vaults still require actual demolition at the final objective"
        );
        assert_eq!(
            &compatibility.runtime().objectives[0].stage_selectors[..5],
            &[2, 2, 2, 2, 1]
        );
        assert_eq!(
            progress_id(&session).as_deref(),
            Some("objective.clear.payahandra_vaults")
        );
        assert_eq!(
            session.snapshot().value.objective_progress.completed_count,
            4
        );
    }

    /// Controlled resource and pose inputs against the actual group-8 Houses.
    /// Returns at the final lethal callback, before its following-pass reclaim
    /// and the source cadence-driven objective and exit producer.
    pub(crate) fn demolish_real_level_two_vaults_with_public_fireballs_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        use crate::campaign::schedule::{CurrentOccupant, ScheduleReceipt};
        use crate::native_world::area_damage;

        fn observe_house_step(
            session: &GameSession<Mc2CampaignBackend>,
            slot: u16,
            history: &mut Vec<(u64, crate::house::HouseStepEvent)>,
        ) -> Option<u16> {
            let mut owner = None;
            for event in session.backend().campaign.simulation().dispatch_events() {
                if let Mc2DispatchEvent::House { events, .. } = event {
                    for event in events {
                        match *event {
                            crate::house::HouseStepEvent::Damaged { entity_index, .. }
                                if entity_index == slot => history.push((session.identity().tick, *event)),
                            crate::house::HouseStepEvent::DestructionStarted { entity_index, attacker_entity_index }
                                if entity_index == slot => {
                                    history.push((session.identity().tick, *event));
                                    owner = Some(attacker_entity_index);
                                }
                            _ => {}
                        }
                    }
                }
            }
            owner
        }

        // Fixed target order: the source Skeleton contests group 27, so visit
        // that vault first. No actor or damage mailbox is changed by the test.
        for (group, selector) in [(27, 21), (27, 54), (22, 21), (22, 54)] {
            let mut destroyed = false;
            let mut seen = false;
            let mut trace_started = false;
            let mut launches = Vec::new();
            let mut impacts = Vec::new();
            let mut contacts = Vec::new();
            let mut house_history = Vec::new();
            let mut destruction_owner = None;
            for _ in 0..192 {
                let sim = session.backend().campaign.simulation();
                let house = sim.ordinary().houses().iter().find(|house|
                    house.active && house.action == 52 && house.xtype == group && house.building_index == selector
                ).copied();
                let Some(house) = house else {
                    if destroyed { break; }
                    assert!(!seen, "group {group} BUILD{selector} left action52 without a destruction callback; matching houses={:?}, events={:?}",
                        sim.ordinary().houses().iter().filter(|house| house.xtype == group).collect::<Vec<_>>(), sim.dispatch_events());
                    session.advance(guard(&session), GameCommand::default()).unwrap();
                    continue;
                };
                seen = true;
                let player = sim.state.entity_index;
                let holder = sim.shared_spells().local_player().enabled_spell_holders[0];
                let packet = sim.shared_spells().pickups().iter()
                    .chain(sim.shared_spells().holders())
                    .chain(sim.shared_spells().dynamic_pickups())
                    .find(|row| row.index == holder).unwrap();
                if packet.active_value != 0 {
                    session.advance(guard(&session), GameCommand::default()).unwrap();
                    if let Some(attacker) = observe_house_step(session, house.entity_index, &mut house_history) {
                        destruction_owner = Some(attacker);
                        destroyed = true;
                        break;
                    }
                    continue;
                }
                let cost = packet.max_mana;
                let holder_active = packet.active_value;
                let holder_level = packet.level_gate;
                let yaw = 1024_i16;
                let mut launch = house.position;
                crate::move_entity(&mut launch, yaw.wrapping_add(1024), 0, 2304);
                let mut position = launch;
                let parent = sim.shared_spells().player_entity();
                let parent_yaw = yaw.wrapping_sub(sim.shared_spells().beyond_sight_auxiliary().next_entity) & 0x07ff;
                crate::move_entity(&mut position, parent_yaw.wrapping_sub(512).wrapping_add(1024), 0, 256);
                let centre = house.position.z.wrapping_add(house.collision_vertical_offset);
                position.z = centre.wrapping_sub(parent.array_fov())
                    .max(sim.canonical_terrain().ground_height(position).wrapping_add(256))
                    .max(sim.canonical_terrain().ground_height(launch).wrapping_add(256));
                launch.z = position.z.wrapping_add(parent.array_fov());
                let (_, pitch) = crate::combat::projectile::projectile_guidance_angles(
                    launch, crate::Position { z: centre, ..house.position },
                );
                let sim = session.backend_mut().campaign.simulation_mut();
                // Refill to the actual source maximum before each shot; this
                // is a declared resource control, not a free cast or a
                // change to the holder's cost or capacity.
                let live = &mut sim.session.state.live;
                let capacity = live.arena.entities[usize::from(player)].max_mana;
                assert!(capacity >= cost && cost > 0);
                live.shared_spells.set_local_player_mana_for_test(capacity);
                let parent = &mut live.arena.entities[usize::from(player)];
                parent.mana = capacity;
                parent.record[148..152].copy_from_slice(&capacity.to_le_bytes());
                if let Some(fire) = live.core.context.spell_fire.as_mut() {
                    fire.caster.mana = capacity;
                }
                sim.set_entity_position(player, position).unwrap();
                sim.state.actual_speed = 0;
                sim.state.target_speed = 0;
                sim.set_level2_player_aim_for_test(yaw, pitch);
                if trace_started {
                    contacts.extend(area_damage::take_effect_damage_trace());
                    impacts.extend(area_damage::take_fireball_impact_birth_trace());
                }
                area_damage::start_fireball_launch_trace();
                area_damage::start_effect_damage_trace(house.entity_index);
                trace_started = true;
                let cast_context = {
                    let sim = session.backend().campaign.simulation();
                    let actor = &sim.entities()[usize::from(player)];
                    let owner = sim.shared_spells().local_player();
                    format!("group={group} target={selector} player action={} life={} mana={} flags={:#x} left={} right={} selected={} sub={} holder={} holder_active={} level={} tick={}",
                        actor.action, actor.life, actor.mana, actor.control_flags,
                        owner.left_spell_slot_raw, owner.right_spell_slot_raw,
                        owner.selected_spell_ui_index, owner.selected_subspell_index, holder,
                        holder_active, holder_level, session.identity().tick)
                };
                session.advance(guard(&session), GameCommand { cast_left: true, ..Default::default() }).unwrap();
                let current_launches = area_damage::take_fireball_launch_trace();
                assert!(current_launches.iter().any(|(_, _, owner)| *owner == player), "public Fireball launch: {current_launches:?}; {cast_context}");
                launches.extend(current_launches);
                let paid = session.backend().campaign.simulation().cf10_production_schedule_receipts().into_iter().any(|receipt| match receipt {
                    ScheduleReceipt::EpilogueCompleted { slot, original, current: CurrentOccupant::Known { selector, .. }, .. } if slot == holder => {
                        original.observed_player_resources().zip(selector.observed_player_resources()).is_some_and(|(before, after)|
                            before.1 >= cost && cost > 0 && after.2 == if before.2 >= 0 { -cost } else { before.2.wrapping_sub(cost) })
                    }
                    _ => false,
                });
                assert!(paid, "the real holder must charge for the public Fireball");
                let mut destruction = observe_house_step(session, house.entity_index, &mut house_history);
                for _ in 0..24 {
                    if destruction.is_some() { break; }
                    session.advance(guard(&session), GameCommand::default()).unwrap();
                    destruction = observe_house_step(session, house.entity_index, &mut house_history);
                }
                if let Some(attacker) = destruction {
                    destruction_owner = Some(attacker);
                    destroyed = true;
                    break;
                }
            }
            if trace_started {
                contacts.extend(area_damage::take_effect_damage_trace());
                impacts.extend(area_damage::take_fireball_impact_birth_trace());
            }
            assert!(destroyed, "public Fireballs must destroy group {group} BUILD{selector}");
            let sim = session.backend().campaign.simulation();
            let player = sim.state.entity_index;
            let attacker = destruction_owner.unwrap();
            let attacker_identity = sim.entities().get(usize::from(attacker)).map(|source|
                (source.index, sim.world_objects().slot_generation(source.index), source.active,
                 source.class, source.model, source.action, source.source_id,
                 source.source_player_entity_index(), source.position));
            let mailbox_writes = contacts.iter().filter(|row| row.mailbox_before != row.mailbox_after)
                .rev().take(32).map(|row| (
                    row.source_slot, row.source_handle, row.pulse.owner, row.pulse.payload,
                    row.mailbox_before, row.mailbox_after,
                    row.source_impact.as_ref().map(|(generation, impact)| (*generation,
                        impact.source_entity_index, impact.parent_entity_index, impact.parent_entity_id)),
                    row.source_raw_impact.as_ref().map(|(generation, source)| (*generation,
                        source.index, source.class, source.model, source.action, source.source_id,
                        source.source_player_entity_index())),
                )).collect::<Vec<_>>();
            assert_eq!(attacker, player,
                "group {group} BUILD{selector} destruction owner; attacker(slot,generation,active,class,model,action,id,player,position)={attacker_identity:?}; house_events={:?}; mailbox_writes(newest first)={mailbox_writes:?}; Fireball impact births(newest first)={:?}",
                house_history.iter().rev().take(32).collect::<Vec<_>>(),
                impacts.iter().rev().take(32).collect::<Vec<_>>());
            let linked_hit = contacts.iter().any(|contact| contact.mailbox_before != contact.mailbox_after
                && contact.mailbox_after.is_some_and(|(_, owner)| owner == session.backend().campaign.simulation().state.entity_index)
                && impacts.iter().any(|&(impact, generation, parent, parent_generation, owner)|
                    contact.source_slot == Some(impact)
                    && (contact.source_impact.as_ref().is_some_and(|(g, row)|
                        *g == generation && row.source_entity_index == impact)
                        || contact.source_raw_impact.as_ref().is_some_and(|(g, row)|
                            *g == generation && row.index == impact))
                    && owner == session.backend().campaign.simulation().state.entity_index
                    && launches.contains(&(parent, parent_generation, owner))));
            assert!(linked_hit, "group {group} BUILD{selector} must accept a paid player Fireball: launches={:?}, impacts={:?}, contacts={:?}",
                launches.iter().rev().take(8).collect::<Vec<_>>(),
                impacts.iter().rev().take(8).collect::<Vec<_>>(),
                contacts.iter().rev().take(8).collect::<Vec<_>>());
        }
    }

    fn await_real_castle_sphere_deposit_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        sphere_slot: u16,
        mana_before: i32,
        sphere_mana: i32,
        event_count_before: usize,
    ) -> i32 {
        let (castle_slot, castle_position, castle_capacity) = {
            let compatibility = session.backend().campaign.simulation();
            let castle = compatibility
                .world_objects()
                .castle()
                .expect("the carried Castle remains live before deposit");
            (castle.source_entity_index, castle.position, castle.mana_capacity)
        };
        let contested_level_two =
            session.backend().campaign.definition().identity == CampaignSelection::LEVEL2;
        let mut tracked_slot = sphere_slot;
        let mut sphere_generation = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .slot_generation(sphere_slot);
        // Stay near this real claim while its defender approaches. Leaving
        // immediately lets the rival reserve word94 again without another
        // ordinary local Possession request to restore the carrier relation.
        if !contested_level_two {
            fly_real_castle_charge_leg_for_test(session, castle_position, true);
        }
        // Source sub_5FD00 returns mana above the live Castle capacity to
        // owned spheres after the defender's full arrival. The gross arrival
        // receipt below still has to account for the entire claimed payload.
        let minimum_mana = mana_before.saturating_add(sphere_mana).min(castle_capacity);
        let wait_start = session.identity().tick;
        let mut source_collected = false;
        let mut collection_receipt: Option<(usize, Option<u16>)> = None;
        // Capture live generations at the observation boundary. A source
        // callback may free and reuse its slot before the next observation.
        let initial_economy = session.backend().campaign.simulation().world_objects();
        let mut merge_cursor = initial_economy.events().len();
        let mut observed_generations = initial_economy.spheres().iter()
            .filter(|sphere| sphere.active && !sphere.pending_delete)
            .map(|sphere| (sphere.source_entity_index,
                initial_economy.slot_generation(sphere.source_entity_index)))
            .collect::<BTreeMap<_, _>>();
        let mut carried_mana = sphere_mana;
        for _ in 0..2_048 {
            let elapsed = session.identity().tick - wait_start;
            if elapsed >= 2_048 {
                break;
            }
            let economy = session.backend().campaign.simulation().world_objects();
            let selected_arrived = collection_receipt.is_some_and(|(index, defender)| {
                defender.is_none_or(|defender| economy.events()[index + 1..].iter().any(|event| matches!(event,
                    crate::native_world::EconomyEvent::CastleDefenderArrived { defender_slot, castle_id, mana }
                        if *defender_slot == defender && *castle_id == castle_slot && *mana >= carried_mana)))
            });
            if economy
                .castle()
                .is_some_and(|castle| castle.mana >= minimum_mana)
                && (!contested_level_two || selected_arrived)
            {
                break;
            }
            if contested_level_two {
                // Source sphere absorption can reclaim the selected slot and
                // carry its complete payload into another live generation.
                // Follow the ordered merge receipts, never a guessed nearby row.
                let mut merged = false;
                for (offset, event) in economy.events()[merge_cursor..].iter().enumerate() {
                    if source_collected {
                        break;
                    }
                    match event {
                        crate::native_world::EconomyEvent::ManaSphereCollected { sphere_id, carrier_id, mana }
                            if *sphere_id == u32::from(tracked_slot) && *carrier_id == u32::from(castle_slot) => {
                                assert_eq!(observed_generations.get(&tracked_slot), Some(&sphere_generation),
                                    "direct Castle collection consumes the observed generation");
                                assert!(*mana >= carried_mana, "the Castle receives the tracked payload");
                                collection_receipt = Some((merge_cursor + offset, None));
                                source_collected = true;
                                continue;
                            }
                        crate::native_world::EconomyEvent::CastleDefenderCollectedSphere { sphere_id, defender_slot, mana }
                            if *sphere_id == u32::from(tracked_slot) => {
                                assert_eq!(observed_generations.get(&tracked_slot), Some(&sphere_generation),
                                    "defender collection consumes the observed generation");
                                let castle = economy.castle().expect("the owned Castle remains live");
                                assert!(economy.castle_children().iter().any(|child|
                                    child.active && child.source_entity_index == *defender_slot
                                        && child.source_class == 3 && child.model == 3 && child.action == 9
                                        && child.id_entity_index == castle.source_id_entity_index
                                        && child.owner_entity_index == castle.owner_entity_index),
                                    "the collector is the real player-owned Castle defender");
                                assert!(*mana >= carried_mana, "the defender receives the tracked payload");
                                collection_receipt = Some((merge_cursor + offset, Some(*defender_slot)));
                                source_collected = true;
                                continue;
                            }
                        _ => {}
                    }
                    if let crate::native_world::EconomyEvent::ManaSphereSpawned { sphere_id, .. } = event {
                        assert_ne!(*sphere_id, u32::from(tracked_slot),
                            "the tracked slot cannot be reborn before its merge receipt");
                    }
                    if let crate::native_world::EconomyEvent::ManaSpheresMerged {
                        target_sphere_id, source_sphere_id, owner_entity_index, mana,
                    } = event
                        && *source_sphere_id == u32::from(tracked_slot)
                    {
                        assert_eq!(observed_generations.get(&tracked_slot), Some(&sphere_generation),
                            "the consumed source generation was live before this source pass");
                        assert_eq!(*owner_entity_index, economy.castle().unwrap().source_id_entity_index,
                            "the source merge retains the player's ownership");
                        assert!(*mana >= carried_mana,
                            "the successor must receive the selected sphere's complete payload");
                        carried_mana = *mana;
                        tracked_slot = u16::try_from(*target_sphere_id)
                            .expect("source sphere slot fits u16");
                        sphere_generation = *observed_generations.get(&tracked_slot)
                            .expect("merge successor was live at the preceding observation boundary");
                        merged = true;
                    }
                }
                merge_cursor = economy.events().len();
                if !source_collected {
                    assert_eq!(economy.slot_generation(tracked_slot), sphere_generation);
                    let sphere = economy
                        .spheres()
                        .iter()
                        .find(|sphere| {
                            sphere.source_entity_index == tracked_slot
                                && sphere.active
                                && !sphere.pending_delete
                        })
                        .unwrap_or_else(|| panic!(
                            "the selected occurrence or its source-merged successor remains until real owned-Castle collection; original={sphere_slot} tracked={tracked_slot} generation={sphere_generation} tick={} castle={:?} selected={:?} defenders={:?} events={:?}",
                            session.identity().tick,
                            economy.castle(),
                            economy.spheres().iter().find(|row| row.source_entity_index == tracked_slot),
                            economy.castle_children(),
                            economy.events()[event_count_before..].iter().filter(|event| matches!(event,
                                crate::native_world::EconomyEvent::ManaSphereClaimed { .. }
                                | crate::native_world::EconomyEvent::ManaSphereCollected { .. }
                                | crate::native_world::EconomyEvent::ManaSpheresMerged { .. }
                                | crate::native_world::EconomyEvent::CastleDefenderCollectedSphere { .. }
                                | crate::native_world::EconomyEvent::CastleDefenderArrived { mana: 1.., .. }
                            )).collect::<Vec<_>>()
                        ));
                    if merged {
                        assert_eq!(sphere.owner_entity_index, economy.castle().unwrap().source_id_entity_index,
                            "the successor remains owned by the player");
                        assert!(sphere.mana >= carried_mana,
                            "the successor retains the transferred source payload");
                    }
                    let castle = economy.castle().unwrap();
                    if sphere.player_entity_index != castle.source_id_entity_index {
                        // Selection + cast + at most31 following callbacks
                        // all count inside the existing2048-visit wait gate.
                        if 2_048 - elapsed < 33 {
                            break;
                        }
                        observed_generations = economy.spheres().iter()
                            .filter(|sphere| sphere.active && !sphere.pending_delete)
                            .map(|sphere| (sphere.source_entity_index,
                                economy.slot_generation(sphere.source_entity_index)))
                            .collect();
                        reclaim_real_castle_sphere_through_public_possession_for_test(
                            session,
                            tracked_slot,
                            sphere_generation,
                            event_count_before,
                        );
                        continue;
                    }
                }
            }
            observed_generations = economy.spheres().iter()
                .filter(|sphere| sphere.active && !sphere.pending_delete)
                .map(|sphere| (sphere.source_entity_index,
                    economy.slot_generation(sphere.source_entity_index)))
                .collect();
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let economy = session.backend().campaign.simulation().world_objects();
        let deposited_mana = economy
            .castle()
            .map(|castle| castle.mana)
            .expect("the carried Castle remains live through deposit");
        if deposited_mana < minimum_mana {
            let events = economy.events()[event_count_before..]
                .iter()
                .filter(|event| match event {
                    crate::native_world::EconomyEvent::ManaSphereClaimed { .. }
                    | crate::native_world::EconomyEvent::ManaSphereCollected { .. }
                    | crate::native_world::EconomyEvent::ManaSpheresMerged { .. }
                    | crate::native_world::EconomyEvent::ManaCarrierSpawned { .. }
                    | crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                        ..
                    } => true,
                    crate::native_world::EconomyEvent::ManaCarrierArrived {
                        mana, ..
                    }
                    | crate::native_world::EconomyEvent::CastleDefenderArrived {
                        mana, ..
                    } => *mana != 0,
                    _ => false,
                })
                .collect::<Vec<_>>();
            eprintln!(
                "CASTLE_DEPOSIT_REFUSAL tick={} sphere={:?} castle={:?} player=(life={},mana={},max={},regen={}) carriers={:?} defenders={:?} events={events:?}",
                session.identity().tick,
                economy
                    .spheres()
                    .iter()
                    .find(|sphere| sphere.source_entity_index == sphere_slot),
                economy.castle(),
                session.snapshot().value.player_vitals.life,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .shared_spells()
                    .player_entity()
                    .mana,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .shared_spells()
                    .player_entity()
                    .max_mana,
                session
                    .backend()
                    .campaign
                    .simulation()
                    .shared_spells()
                    .player_entity()
                    .mana_regen,
                economy.carriers(),
                economy
                    .castle_children()
                    .iter()
                    .filter(|child| child.active
                        && child.source_class == 3
                        && child.model == 3
                        && child.action == 9)
                    .map(|child| (
                        child.source_entity_index,
                        economy.slot_generation(child.source_entity_index),
                        child.id_entity_index,
                        child.player_entity_index,
                        child.target_sphere_slot,
                        child.life,
                        child.mana,
                        child.position,
                    ))
                    .collect::<Vec<_>>(),
            );
        }
        if contested_level_two {
            let (index, defender) = collection_receipt.expect("the selected generation has a source collection receipt");
            assert!(defender.is_none_or(|defender| economy.events()[index + 1..].iter().any(|event| matches!(event,
                crate::native_world::EconomyEvent::CastleDefenderArrived { defender_slot, castle_id, mana }
                    if *defender_slot == defender && *castle_id == castle_slot && *mana >= carried_mana))),
                "the same defender delivers the complete tracked payload to the owned Castle");
        }
        assert!(
            deposited_mana >= minimum_mana,
            "the ordinary stage-one carrier must retain the capacity-bounded deposit of claimed sphere {sphere_slot}: before={mana_before}, sphere={sphere_mana}, capacity={castle_capacity}, after={deposited_mana}"
        );
        let castle_deposit = economy.events()[event_count_before..]
            .iter()
            .filter_map(|event| match event {
                crate::native_world::EconomyEvent::ManaSphereCollected {
                    carrier_id,
                    mana,
                    ..
                } if *carrier_id == u32::from(castle_slot) => Some(*mana),
                crate::native_world::EconomyEvent::ManaCarrierArrived {
                    castle_id,
                    mana,
                    ..
                }
                | crate::native_world::EconomyEvent::CastleDefenderArrived {
                    castle_id,
                    mana,
                    ..
                } if *castle_id == castle_slot => Some(*mana),
                _ => None,
            })
            .fold(0_i32, i32::saturating_add);
        assert!(
            castle_deposit >= sphere_mana,
            "the persistent root/carrier/defender deposit events must account for the claimed payload: sphere={sphere_slot}, claimed={sphere_mana}, deposited={castle_deposit}"
        );
        if contested_level_two {
            fly_real_castle_charge_leg_for_test(session, castle_position, true);
        }
        deposited_mana
    }

    fn public_bee_source_attributed_damage_for_test(
        before: &crate::native_world::Mc2Simulation,
        after: &crate::native_world::Mc2Simulation,
    ) -> Option<u32> {
        use crate::native_world::EconomyEvent;

        let player = before.shared_spells().player_entity();
        let current_player = after.shared_spells().player_entity();
        if player.life <= 0
            || current_player.life <= 0
            || current_player.index != player.index
            || after.shared_spells().local_player().enabled_spell_holders
                != before.shared_spells().local_player().enabled_spell_holders
        {
            return None;
        }
        let event_start = before.world_objects().events().len();
        let new_events = after.world_objects().events().get(event_start..)?;
        let player_damage = new_events
            .iter()
            .filter_map(|event| match event {
                EconomyEvent::DamageApplied {
                    target_entity_index,
                    attacker_entity_index,
                    damage,
                    lethal,
                } if *target_entity_index == player.index => {
                    Some((*attacker_entity_index, *damage, *lethal))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        if player_damage.is_empty() {
            return (current_player.life >= player.life).then_some(0);
        }
        // Later source slots publish for the following player visit; reused
        // earlier slots can publish and be consumed in this same pass. Admit
        // exactly one actual source consumption before flight/upkeep;
        // other damage, shield outcomes, lethal damage and duplicate receipts
        // do not acquire permission from a coincident nearby Bee.
        let [(attacker, applied_damage, false)] = player_damage.as_slice() else {
            return None;
        };
        if *applied_damage == 500 {
            // The staged strip allocator also creates the real upstream
            // Dragon. A scheduled owner-qualified impact can be consumed
            // before the Bee pilot's movement, even with no prior mailbox.
            // Reuse the owning Dragon effect/impact proof; never infer this
            // damage from terrain redirection or a nearby hostile creature.
            let root = before
                .world_objects()
                .authored_class5()
                .iter()
                .find(|root| root.source_entity_index == *attacker)?;
            let current_root = after
                .world_objects()
                .authored_class5()
                .iter()
                .find(|root| root.source_entity_index == *attacker)?;
            if !public_bee_current_dragon_occurrence_is_qualified_for_test(
                root,
                current_root,
                before.world_objects().slot_generation(*attacker),
                after.world_objects().slot_generation(*attacker),
                *attacker,
            ) || level_three_source_attributed_retreat_damage_for_test(before, after)
                != Some(500)
                || level_three_player_raw_mailbox_for_test(after) != (500, 0)
            {
                return None;
            }
            let damaged_life = player.life.checked_sub(500)?;
            let regeneration = before.player_life_regen_for_test().max(0);
            return (damaged_life..=damaged_life.saturating_add(regeneration))
                .contains(&current_player.life)
                .then_some(500);
        }
        let (pending_damage, pending_attacker) = level_three_player_raw_mailbox_for_test(before);
        let source = before
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == *attacker)?;
        let current = after
            .world_objects()
            .bee_creatures()
            .iter()
            .find(|bee| bee.source_entity_index == *attacker)?;
        if !public_bee_pending_attacker_is_qualified_for_test(
            source,
            current,
            before.world_objects().slot_generation(*attacker),
            after.world_objects().slot_generation(*attacker),
            player.index,
            *attacker,
        ) {
            return None;
        }
        let pulse = i32::from(source.subspell_index);
        if *attacker < player.index {
            // A recycled authored slot can precede the local player. The
            // real action18 publisher then queues and the player consumes in
            // this same ascending source pass, before the player's movement.
            // Qualify the actual contact cadence/position and consumed raw
            // payload; a nearby Bee does not attest another actor's receipt.
            if pending_damage != 0
                || pending_attacker != 0
                || *applied_damage != pulse
                || level_three_player_raw_mailbox_for_test(after) != (pulse, 0)
                || !public_bee_same_pass_contact_is_due_for_test(
                    source,
                    current,
                    before.state.position,
                )
            {
                return None;
            }
            let damaged_life = player.life.checked_sub(pulse)?;
            let regeneration = before.player_life_regen_for_test().max(0);
            return (damaged_life..=damaged_life.saturating_add(regeneration))
                .contains(&current_player.life)
                .then_some(u32::try_from(pulse).ok()?);
        }
        if *attacker == player.index
            || pending_attacker != *attacker
            || pending_damage <= 0
            || pending_damage != *applied_damage
        {
            return None;
        }
        if pending_damage != pulse {
            // sub_5EFA0 leaves its applied payload when clearing the owner.
            // The first following Bee contact adds200 to that ownerless
            // residue. A later owned contact overwrites it with200 instead.
            // Qualify the retained residue with the last actual player receipt
            // and its retained authored occurrence, including real death;
            // an unrelated prior attacker cannot
            // turn a coincident Bee into permission for aggregate damage.
            let retained = pending_damage.checked_sub(pulse)?;
            if !public_bee_aggregate_payload_matches_source_for_test(pending_damage, pulse, retained)
                || !public_bee_prior_retained_payload_is_qualified_for_test(
                    before, after, player.index, retained,
                )
            {
                return None;
            }
        }
        // Consume the exact authoritative pending amount, then bound only
        // source upkeep regeneration. The event amount must already match it.
        let damaged_life = player.life.checked_sub(pending_damage)?;
        let regeneration = before.player_life_regen_for_test().max(0);
        (damaged_life..=damaged_life.saturating_add(regeneration))
            .contains(&current_player.life)
            .then_some(u32::try_from(pending_damage).ok()?)
    }

    #[test]
    fn campaign_backend_public_bee_aggregate_payload_requires_exact_retained_source_amount() {
        assert!(public_bee_aggregate_payload_matches_source_for_test(
            400, 200, 200
        ));
        assert!(public_bee_aggregate_payload_matches_source_for_test(
            600, 200, 400
        ));
        for (pending, pulse, prior) in [
            (400, 200, 500),
            (400, 200, 400),
            (450, 200, 250),
            (400, 250, 200),
            (400, 200, 0),
            (-400, 200, 200),
        ] {
            assert!(!public_bee_aggregate_payload_matches_source_for_test(
                pending, pulse, prior
            ));
        }
    }

    #[test]
    fn public_bee_flight_admits_decoded_positive_strafe_but_rejects_modifiers() {
        let input = campaign_player_command(&GameCommand {
            lateral: LateralControl::Positive,
            ..GameCommand::default()
        });
        let mut state = crate::FlightState {
            speed_spell_holder_index: 256,
            ..crate::FlightState::default()
        };
        crate::decode_movement(input.flags.cast_unsigned(), &mut state);
        assert_eq!(state.strafe_speed, crate::STRAFE_STEP);
        assert!(public_bee_flight_state_is_unmodified_for_test(state));
        assert!(!level_three_public_macro_state_is_unmodified(state));
        assert!(!public_bee_flight_state_is_unmodified_for_test(
            crate::FlightState {
                speed_modifier: 1,
                ..state
            }
        ));
        assert!(!public_bee_flight_state_is_unmodified_for_test(
            crate::FlightState {
                immobilize_counter: 1,
                ..state
            }
        ));
        assert!(!public_bee_flight_state_is_unmodified_for_test(
            crate::FlightState {
                strafe_speed: crate::SOURCE_STRAFE_MAXIMUM + 1,
                ..state
            }
        ));
    }

    fn step_public_bee_command_with_shot_trace_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        command: GameCommand,
        terminal_rows: &mut BTreeSet<u16>,
        payment: Option<(u16, i32)>,
    ) -> (Vec<(u16, u32, u16)>, Vec<(u16, u32, u16, u32, u16)>, bool) {
        let before = session.backend().campaign.simulation();
        let holders = before.shared_spells().local_player().enabled_spell_holders;
        let mut predicted = session.backend().campaign.clone();
        let evidence = predicted.step_with_tuning(
            session.backend().campaign_player_command(&command).unwrap(),
            CAMPAIGN_SPEED_INDEX,
            session.backend().flight_binding.tuning(),
        );
        let after = predicted.simulation();
        assert!(
            public_bee_source_attributed_damage_for_test(before, after).is_some(),
            "only a nonlethal, current-generation pending source Bee attack may reduce player life: tick={} command={command:?} life_before={} life_after={} raw_before={:?} raw_after={:?} regen_before={} source_bees_before={:?} source_bees_after={:?} player_damage_events={:?} motion={:?}",
            session.identity().tick,
            before.shared_spells().player_entity().life,
            after.shared_spells().player_entity().life,
            level_three_player_raw_mailbox_for_test(before),
            level_three_player_raw_mailbox_for_test(after),
            before.player_life_regen_for_test(),
            before.world_objects().bee_creatures().iter().map(|row| (
                row.authored_index(), row.source_entity_index,
                before.world_objects().slot_generation(row.source_entity_index),
                row.action, row.life, row.active, row.target_entity_index,
                row.subspell_index, row.position,
            )).collect::<Vec<_>>(),
            after.world_objects().bee_creatures().iter().map(|row| (
                row.authored_index(), row.source_entity_index,
                after.world_objects().slot_generation(row.source_entity_index),
                row.action, row.life, row.active, row.target_entity_index,
                row.subspell_index, row.position,
            )).collect::<Vec<_>>(),
            after.world_objects().events().iter().filter(|event| matches!(event,
                crate::native_world::EconomyEvent::DamageApplied { target_entity_index, .. }
                if *target_entity_index == before.state.entity_index
            )).collect::<Vec<_>>(),
            evidence.iter().map(|step| (step.movement_resolution, step.before, step.proposed, step.committed)).collect::<Vec<_>>(),
        );
        assert_eq!(
            after.shared_spells().local_player().enabled_spell_holders,
            holders
        );
        assert!(public_bee_flight_state_is_unmodified_for_test(after.state));
        assert!(
            !predicted
                .events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        );
        assert!(evidence.iter().all(|step| !matches!(
            step.movement_resolution,
            "rejected" | "rejected-and-stopped" | "recovered-after-reject"
        )));
        let predicted_hash = predicted.state_hash();
        let predicted_state = after.state;
        // Start after the detached forecast so these receipts describe only
        // the actual accepted public input and its source callbacks.
        if payment.is_some() { crate::native_world::area_damage::start_fireball_launch_trace(); }
        session.step(guard(session), command).unwrap();
        let (launches, births, paid) = if let Some((holder, cost)) = payment {
            (crate::native_world::area_damage::take_fireball_launch_trace(),
             crate::native_world::area_damage::take_fireball_impact_birth_trace(),
             nyphur_paid_fireball_for_test(session, holder, cost))
        } else { (Vec::new(), Vec::new(), false) };
        assert_eq!(session.backend().campaign.state_hash(), predicted_hash);
        assert_eq!(
            session.backend().campaign.simulation().state,
            predicted_state
        );
        for bee in session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .bee_creatures()
        {
            if bee.life < 0 && bee.action == 20 {
                if let Some(row) = bee.authored_index() {
                    terminal_rows.insert(row);
                }
            }
        }
        (launches, births, paid)
    }

    fn public_bee_navigation_with_pursuit_goal_for_test(
        session: &GameSession<Mc2CampaignBackend>,
        target: crate::Position,
        stop: bool,
        pursuing: bool,
    ) -> GameCommand {
        let compatibility = session.backend().campaign.simulation();
        let state = compatibility.state;
        let desired = crate::heading_for_positions(state.position, target) as i16;
        let heading_error = crate::turn_toward(state.yaw, desired, 1_024).unsigned_abs();
        let brake = if state.target_speed < 0 {
            LongitudinalControl::Accelerate
        } else if state.target_speed > 0 {
            LongitudinalControl::Decelerate
        } else {
            LongitudinalControl::Coast
        };
        let longitudinal = if stop || heading_error > 256 {
            brake
        } else {
            LongitudinalControl::Accelerate
        };
        let roll_axis = public_bee_source_roll_for_test(state, desired);
        let mut command = GameCommand {
            longitudinal,
            roll_axis,
            ..GameCommand::default()
        };

        // Pitch is terrain-relative and retains its previous effective angle
        // when the signed accumulator is zero. Use the actual source flight
        // routine to choose the next height, including admission/floor/ceiling.
        if !stop {
            let mut best_pitch = None;
            for axis in -127_i16..=127 {
                let candidate = GameCommand {
                    pitch_axis: axis as i8,
                    ..command.clone()
                };
                let mut motion = state;
                let mut context = crate::FlightContext::default();
                let terrain = compatibility.canonical_terrain().clone();
                // Integer pitch integration can leave the first committed
                // height unchanged. Hold the proposed ordinary input across a
                // short source horizon so zero does not win that initial tie.
                let mut admitted = true;
                for _ in 0..8 {
                    let evidence = crate::step_outer_turn_with_context_and_tuning(
                        &mut motion,
                        campaign_player_command(&candidate),
                        CAMPAIGN_SPEED_INDEX,
                        compatibility.profile(),
                        &terrain,
                        &mut context,
                        session.backend().flight_binding.tuning(),
                    );
                    if evidence.iter().any(|step| {
                        matches!(
                            step.movement_resolution,
                            "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                        )
                    }) {
                        admitted = false;
                        break;
                    }
                }
                if !admitted {
                    continue;
                }
                let mut planar_before = state.position;
                planar_before.z = target.z;
                let far_pursuit =
                    pursuing && crate::distance_3d_wrapped(planar_before, target) > 3_072;
                let mut planar_after = motion.position;
                planar_after.z = target.z;
                let planar_error = crate::distance_3d_wrapped(planar_after, target);
                let height_error = i32::from(motion.position.z).abs_diff(i32::from(target.z));
                // A far moving target requires closing XY range. Greedily
                // minimizing only height can spend the entire pursuit horizon
                // diving/climbing with little source forward translation.
                // Preserve height priority for explicit climbs/route settlement.
                let score = (
                    if far_pursuit {
                        planar_error
                    } else {
                        height_error
                    },
                    if far_pursuit { height_error } else { 0 },
                    motion.pitch_accumulator.unsigned_abs(),
                    axis.unsigned_abs(),
                );
                if best_pitch.as_ref().is_none_or(|(best, _)| score < *best) {
                    best_pitch = Some((score, axis as i8));
                }
            }
            command.pitch_axis = best_pitch
                .expect("source flight admits a next Bee pursuit height")
                .1;
        }

        let mut rejection_census = Vec::new();
        let mut safe = |candidate: &GameCommand| {
            let mut predicted = session.backend().campaign.clone();
            let evidence = predicted.step_with_tuning(
                campaign_player_command(candidate),
                CAMPAIGN_SPEED_INDEX,
                session.backend().flight_binding.tuning(),
            );
            let after = predicted.simulation();
            let attributed_damage =
                public_bee_source_attributed_damage_for_test(compatibility, after);
            if attributed_damage.is_none()
                || after.shared_spells().local_player().enabled_spell_holders
                    != compatibility
                        .shared_spells()
                        .local_player()
                        .enabled_spell_holders
                || !public_bee_flight_state_is_unmodified_for_test(after.state)
                || predicted.events().iter().any(|event| {
                    matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                })
                || evidence.iter().any(|step| {
                    matches!(
                        step.movement_resolution,
                        "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                    )
                })
            {
                rejection_census.push(format!(
                    "candidate={candidate:?}; attributed_bee_damage={attributed_damage:?} life_guard={} player_before=(life={},mana={},max={},regen={},flags={:#x}) player_after=(life={},mana={},max={},regen={},flags={:#x}); holder_guard={} holders_after={:?}; modifier_guard={} state_after={:?}; movement={:?}; dispatch_errors={:?}; bees_after={:?}",
                    attributed_damage.is_some(),
                    compatibility.shared_spells().player_entity().life,
                    compatibility.shared_spells().player_entity().mana,
                    compatibility.shared_spells().player_entity().max_mana,
                    compatibility.shared_spells().player_entity().mana_regen,
                    compatibility.shared_spells().player_entity().control_flags,
                    after.shared_spells().player_entity().life,
                    after.shared_spells().player_entity().mana,
                    after.shared_spells().player_entity().max_mana,
                    after.shared_spells().player_entity().mana_regen,
                    after.shared_spells().player_entity().control_flags,
                    after.shared_spells().local_player().enabled_spell_holders == compatibility.shared_spells().local_player().enabled_spell_holders,
                    after.shared_spells().local_player().enabled_spell_holders,
                    public_bee_flight_state_is_unmodified_for_test(after.state),
                    after.state,
                    evidence.iter().map(|step| (step.movement_resolution, step.before, step.proposed, step.committed)).collect::<Vec<_>>(),
                    predicted.events().iter().filter(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })).collect::<Vec<_>>(),
                    after.world_objects().bee_creatures().iter().map(|bee| (
                        bee.authored_index(), bee.source_entity_index,
                        after.world_objects().slot_generation(bee.source_entity_index),
                        bee.action, bee.life, bee.position, bee.pending_damage,
                        bee.pending_attacker_entity_index, bee.damage_attacker_entity_index,
                    )).collect::<Vec<_>>(),
                ));
                rejection_census.push(format!(
                    "damage_packet raw_before={:?} raw_after={:?} shared_before={:?} shared_after={:?} new_economy_events={:?}",
                    level_three_player_raw_mailbox_for_test(compatibility),
                    level_three_player_raw_mailbox_for_test(after),
                    compatibility.shared_spells().player_entity(),
                    after.shared_spells().player_entity(),
                    after.world_objects().events().get(compatibility.world_objects().events().len()..),
                ));
                return None;
            }
            Some((
                u32::from(crate::turn_toward(after.state.yaw, desired, 1_024).unsigned_abs()),
                crate::distance_3d_wrapped(after.state.position, target),
                after.state.roll_accumulator.unsigned_abs(),
            ))
        };
        if safe(&command).is_some() {
            return command;
        }
        // Every fallback still passes the complete live callback preview and
        // the independent existing assertions in the actual step consumer.
        let selected = [
            brake,
            LongitudinalControl::Coast,
            LongitudinalControl::Accelerate,
        ]
        .into_iter()
        .flat_map(|longitudinal| {
            let base = command.clone();
            [roll_axis, 0, -127, 127]
                .into_iter()
                .map(move |roll_axis| GameCommand {
                    longitudinal,
                    roll_axis,
                    ..base.clone()
                })
        })
        .filter_map(|candidate| safe(&candidate).map(|score| (score, candidate)))
        .min_by_key(|(score, _)| *score);
        selected.unwrap_or_else(|| {
            panic!(
                "no source-safe ordinary Bee navigation command: tick={} target={target:?} desired={desired} stop={stop} state_before={state:?} holders_before={:?} raw_player={:?}; rejected ideal plus12 stencil candidates={rejection_census:#?}",
                session.identity().tick,
                compatibility.shared_spells().local_player().enabled_spell_holders,
                compatibility.entities().get(usize::from(state.entity_index)),
            )
        }).1
    }

    fn public_bee_clear_shot_for_test(
        session: &GameSession<Mc2CampaignBackend>,
    ) -> Option<GameCommand> {
        let compatibility = session.backend().campaign.simulation();
        let player = compatibility.state.entity_index;
        let holders = compatibility
            .shared_spells()
            .local_player()
            .enabled_spell_holders;
        let tuning = session.backend().flight_binding.tuning();
        let motion = public_bee_escape_command_for_test(compatibility);
        let mut aim_forecast = session.backend().campaign.clone();
        for lead in 1..=8 {
            aim_forecast.step_with_tuning(
                campaign_player_command(&public_bee_escape_command_for_test(
                    aim_forecast.simulation(),
                )),
                CAMPAIGN_SPEED_INDEX,
                tuning,
            );
            if ![1, 4, 8].contains(&lead) {
                continue;
            }
            // Cast emission uses the next parent callback and always left256.
            let mut body = session.backend().campaign.clone();
            body.step_with_tuning(
                campaign_player_command(&motion),
                CAMPAIGN_SPEED_INDEX,
                tuning,
            );
            let state = body.simulation().state;
            let mut launch = state.position;
            crate::move_entity(&mut launch, state.yaw.wrapping_sub(512), 0, 256);
            if crate::FlightWorld::ground_height(compatibility.canonical_terrain(), launch)
                > launch.z
            {
                launch = state.position;
            }
            launch.z = launch.z.wrapping_add(state.entity_fov);
            for target in aim_forecast
                .simulation()
                .world_objects()
                .bee_creatures()
                .iter()
                .filter(|bee| bee_is_public_target_for_test(bee))
            {
                let mut aim = target.position;
                aim.z = aim
                    .z
                    .wrapping_sub(crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET);
                let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(launch, aim);
                // Source acquisition can replace pitch immediately. These
                // offsets are only candidates; full callbacks decide whether
                // acquisition or the retained ballistic path delivers250.
                for loft in [0_i16, -128, -256, -384, -512] {
                    let command = GameCommand {
                        select_spell: Some(SemanticId::parse("spell.fireball").unwrap()),
                        cast_selected: true,
                        look_yaw: yaw.wrapping_sub(state.yaw),
                        look_pitch: pitch.wrapping_add(loft).wrapping_sub(state.display_pitch),
                        ..motion.clone()
                    };
                    let trace = std::env::var_os("MC_PUBLIC_BEE_MISS_DIAGNOSTIC").is_some()
                        && lead == 1
                        && target.authored_index() == Some(149)
                        && [0, -512].contains(&loft);
                    if trace {
                        eprintln!(
                            "BEE_MISS_AIM tick={} lead={lead} loft={loft} actual_parent={:?} predicted_parent={state:?} launch={launch:?} target={:?} aim={aim:?} command={command:?}",
                            session.identity().tick,
                            compatibility.state,
                            target
                        );
                    }
                    let mut predicted = session.backend().campaign.clone();
                    let mut hit = false;
                    let mut safe = true;
                    for callback in 0..=24 {
                        let before = predicted.simulation().clone();
                        let input = if callback == 0 {
                            session.backend().campaign_player_command(&command).unwrap()
                        } else {
                            campaign_player_command(&public_bee_escape_command_for_test(&before))
                        };
                        let evidence =
                            predicted.step_with_tuning(input, CAMPAIGN_SPEED_INDEX, tuning);
                        let after = predicted.simulation();
                        safe &= public_bee_source_attributed_damage_for_test(&before, after)
                            .is_some()
                            && after.shared_spells().player_entity().life > 0
                            && after.shared_spells().local_player().enabled_spell_holders
                                == holders
                            && public_bee_flight_state_is_unmodified_for_test(after.state)
                            && !predicted.events().iter().any(|event| {
                                matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })
                            })
                            && evidence.iter().all(|step| {
                                !matches!(
                                    step.movement_resolution,
                                    "rejected" | "rejected-and-stopped" | "recovered-after-reject"
                                )
                            });
                        if trace {
                            eprintln!(
                                "BEE_MISS_CALLBACK callback={callback} safe={safe} damage_admission={:?} alive={} holders={} modifier={} parent={:?} motion={:?} errors={:?} flyers={:?} impacts={:?} bees={:?}",
                                public_bee_source_attributed_damage_for_test(&before, after),
                                after.shared_spells().player_entity().life > 0,
                                after.shared_spells().local_player().enabled_spell_holders
                                    == holders,
                                public_bee_flight_state_is_unmodified_for_test(after.state),
                                after.state,
                                evidence
                                    .iter()
                                    .map(|step| (
                                        step.movement_resolution,
                                        step.before,
                                        step.proposed,
                                        step.committed
                                    ))
                                    .collect::<Vec<_>>(),
                                predicted
                                    .events()
                                    .iter()
                                    .filter(|event| matches!(
                                        event,
                                        crate::native_world::Mc2DispatchEvent::Error { .. }
                                    ))
                                    .collect::<Vec<_>>(),
                                after
                                    .world_objects()
                                    .fireball_projectiles()
                                    .iter()
                                    .filter(|row| row.owner_entity_index == player)
                                    .map(|row| (
                                        row.source_entity_index,
                                        after.world_objects().slot_generation(row.source_entity_index),
                                        row.position,
                                        (row.yaw, row.pitch, row.roll, row.fov, row.actual_speed),
                                        row.target_source_entity_index,
                                        row.acquisition_attempted,
                                        row.life,
                                        row.active,
                                        crate::FlightWorld::ground_height(
                                            after.canonical_terrain(),
                                            row.position
                                        ),
                                    ))
                                    .collect::<Vec<_>>(),
                                after
                                    .world_objects()
                                    .model17_spawned_children()
                                    .iter()
                                    .filter(|row| row.source_class == 10
                                        && row.model == 0
                                        && row.parent_entity_id == player)
                                    .map(|row| (
                                        row.source_entity_index,
                                        row.position,
                                        row.life,
                                        row.active,
                                        row.parent_entity_index,
                                        row.target_source_entity_index,
                                        row.subspell_index,
                                        crate::FlightWorld::ground_height(
                                            after.canonical_terrain(),
                                            row.position
                                        ),
                                    ))
                                    .collect::<Vec<_>>(),
                                after
                                    .world_objects()
                                    .bee_creatures()
                                    .iter()
                                    .map(|row| (
                                        row.authored_index(),
                                        row.source_entity_index,
                                        after.world_objects().slot_generation(row.source_entity_index),
                                        row.position,
                                        row.action,
                                        row.life,
                                        row.pending_damage,
                                        row.pending_attacker_entity_index,
                                        row.damage_attacker_entity_index,
                                    ))
                                    .collect::<Vec<_>>(),
                            );
                        }
                        if !safe {
                            break;
                        }
                        hit |= before.world_objects().bee_creatures().iter().any(|bee| {
                            bee_is_public_target_for_test(bee)
                                && after.world_objects().bee_creatures().iter().any(|current| {
                                    current.source_entity_index == bee.source_entity_index
                                        && after
                                            .world_objects()
                                            .slot_generation(current.source_entity_index)
                                            == before
                                                .world_objects()
                                                .slot_generation(bee.source_entity_index)
                                        && current.life == bee.life.wrapping_sub(250)
                                        && current.damage_attacker_entity_index == player
                                })
                        });
                        // The source makes one acquisition attempt. Once both
                        // the real own flyer and its impact have retired, later
                        // neutral callbacks cannot turn this candidate into a hit.
                        if !hit
                            && callback >= 2
                            && !after
                                .world_objects()
                                .fireball_projectiles()
                                .iter()
                                .any(|row| row.owner_entity_index == player)
                            && !after
                                .world_objects()
                                .model17_spawned_children()
                                .iter()
                                .any(|row| {
                                    row.source_class == 10
                                        && row.model == 0
                                        && row.parent_entity_id == player
                                })
                        {
                            break;
                        }
                    }
                    if hit && safe {
                        return Some(command);
                    }
                }
            }
        }
        None
    }

    pub(super) fn public_bee_needs_castle_recovery_for_test(
        compatibility: &crate::native_world::Mc2Simulation,
        cost: i32,
    ) -> bool {
        let player = compatibility.shared_spells().player_entity();
        let (pending, _) = level_three_player_raw_mailbox_for_test(compatibility);
        let mut contact_visits = BTreeSet::new();
        for bee in compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .filter(|bee| bee_is_public_target_for_test(bee))
        {
            if let Ok(window) = u8::try_from(bee.action_window) {
                if window != 0 {
                    for visit in 0_u8..24 {
                        if bee.source_byte_3e.wrapping_add(visit) % window == 0 {
                            contact_visits.insert(visit);
                        }
                    }
                }
            }
        }
        compatibility.shared_spells().player_mana() < cost
            || public_bee_contact_reserve_for_visits_for_test(
                player.life,
                pending,
                contact_visits.len().max(2),
            )
    }

    fn fire_public_bee_exchange_for_test(
        session: &mut GameSession<Mc2CampaignBackend>,
        authored_index: u16,
        terminal_rows: &mut BTreeSet<u16>,
    ) -> Vec<BeeFireballDamageReceipt> {
        let holder_index = session
            .backend()
            .campaign
            .simulation()
            .shared_spells()
            .local_player()
            .enabled_spell_holders[0];
        // Readiness and mana come from the acquired source holder. If needed,
        // fly to the existing owned Castle and observe its real upkeep.
        let cost = {
            let shared = session.backend().campaign.simulation().shared_spells();
            shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .expect("carried Fireball holder")
                .mana_cost
        };
        if public_bee_needs_castle_recovery_for_test(session.backend().campaign.simulation(), cost)
        {
            recover_public_bee_at_owned_castle_for_test(session, cost, terminal_rows);
        }
        for _ in 0..=24 {
            let compatibility = session.backend().campaign.simulation();
            let player = compatibility.state.entity_index;
            let shared = compatibility.shared_spells();
            let holder = shared
                .pickups()
                .iter()
                .chain(shared.holders())
                .chain(shared.dynamic_pickups())
                .find(|holder| holder.index == holder_index)
                .expect("live Fireball holder");
            if holder.active_value == 0
                && !compatibility
                    .world_objects()
                    .fireball_projectiles()
                    .iter()
                    .any(|row| row.owner_entity_index == player)
                && !compatibility
                    .world_objects()
                    .model17_spawned_children()
                    .iter()
                    .any(|row| {
                        row.source_class == 10 && row.model == 0 && row.parent_entity_id == player
                    })
            {
                break;
            }
            let command =
                public_bee_escape_command_for_test(session.backend().campaign.simulation());
            step_public_bee_command_for_test(session, command, terminal_rows);
        }
        let mut aimed = None;
        let mut selected_shot = None;
        let mut previous_target: Option<(u16, u32, crate::Position)> = None;
        let mut braking_for_cast = false;
        let mut source_route: Option<Vec<crate::Position>> = None;
        let mut route_index = 0_usize;
        let mut attempted_sites = BTreeSet::new();
        let trace_navigation = std::env::var_os("MC_PUBLIC_BEE_NAVIGATION_DIAGNOSTIC").is_some();
        for _ in 0..640 {
            let compatibility = session.backend().campaign.simulation();
            let Some(bee) = compatibility
                .world_objects()
                .bee_creatures()
                .iter()
                .find(|bee| bee.authored_index() == Some(authored_index) && bee.life >= 0)
                .copied()
            else {
                return Vec::new();
            };
            if public_bee_needs_castle_recovery_for_test(compatibility, cost) {
                if trace_navigation {
                    eprintln!(
                        "BEE_EXCHANGE_RECOVERY tick={} authored={} life={} mana={} mailbox={:?}",
                        session.identity().tick,
                        authored_index,
                        compatibility.shared_spells().player_entity().life,
                        compatibility.shared_spells().player_mana(),
                        level_three_player_raw_mailbox_for_test(compatibility)
                    );
                }
                recover_public_bee_at_owned_castle_for_test(session, cost, terminal_rows);
                // Replan from the real recovered pose. Never retain a stale
                // stopped casting site beside the swarm through a Castle leg.
                source_route = None;
                route_index = 0;
                previous_target = None;
                braking_for_cast = false;
                continue;
            }
            let state = compatibility.state;
            let close = crate::distance_3d_wrapped(state.position, bee.position) <= 3_072;
            if close && bee_is_public_target_for_test(&bee) && source_route.is_none() {
                if trace_navigation {
                    eprintln!(
                        "BEE_SHOT_ATTEMPT tick={} authored={} player={:?} bee={:?}",
                        session.identity().tick,
                        authored_index,
                        state.position,
                        bee.position
                    );
                }
                if let Some(command) = public_bee_clear_shot_for_test(session) {
                    selected_shot = Some(command);
                    aimed = Some(bee);
                    break;
                }
                attempted_sites.insert((
                    state.position.x.to_be_bytes()[0],
                    state.position.y.to_be_bytes()[0],
                ));
                // A flying Bee's occupied tile need not admit player movement.
                // Reach a nearby source-admitted firing site instead; actual
                // arrival must still pass the complete public cast forecast.
                let mut sites = Vec::new();
                for radius in [512_i16, 1_024, 1_536, 2_048] {
                    for heading in [0_i16, 256, 512, 768, 1_024, 1_280, 1_536, 1_792] {
                        let mut site = bee.position;
                        crate::move_entity(&mut site, heading, 0, radius);
                        let tile = (site.x.to_be_bytes()[0], site.y.to_be_bytes()[0]);
                        if attempted_sites.contains(&tile) {
                            continue;
                        }
                        site.z = crate::FlightWorld::ground_height(
                            compatibility.canonical_terrain(),
                            site,
                        )
                        .wrapping_add(compatibility.profile().ground_clearance);
                        if crate::distance_3d_wrapped(site, bee.position) > 3_072 {
                            continue;
                        }
                        // The observed miss hits an intervening terrain probe,
                        // not the Bee. Do not route to another low site behind
                        // that same ridge. Filter the actual source straight
                        // guidance corridor before spending public flight on it;
                        // the full cast forecast at arrival still owns admission.
                        let mut top = bee.position;
                        top.z = top.z.wrapping_add(
                            compatibility.entities()[usize::from(bee.source_entity_index)]
                                .collision_target()
                                .collision_vertical_offset,
                        );
                        let (yaw, pitch) =
                            crate::combat::projectile::projectile_guidance_angles(site, top);
                        let mut probe = site;
                        let mut clear = true;
                        let mut reached = false;
                        for _ in 0..12 {
                            if crate::distance_3d_wrapped(probe, top) <= 384 {
                                reached = true;
                                break;
                            }
                            crate::move_entity(
                                &mut probe,
                                yaw,
                                pitch,
                                crate::spells::fireball::FIREBALL_SPEED,
                            );
                            if crate::FlightWorld::ground_height(
                                compatibility.canonical_terrain(),
                                probe,
                            ) > probe.z
                                || crate::FlightWorld::ceiling_height(
                                    compatibility.canonical_terrain(),
                                    probe,
                                )
                                .is_some_and(|ceiling| probe.z > ceiling)
                            {
                                clear = false;
                                break;
                            }
                        }
                        if clear && reached {
                            sites.push(site);
                        }
                    }
                }
                let (waypoints, edges, _) = level_three_source_route_to_sites_for_test(
                    session, state.position, sites, &[], 0,
                ).unwrap_or_else(|| panic!("no untried firing site near the current living Bee lies in the source-admitted terrain component: player={:?} bee={:?} attempted={attempted_sites:?}", state.position, bee.position));
                if trace_navigation {
                    eprintln!(
                        "BEE_SOURCE_ROUTE tick={} edges={edges} waypoints={waypoints:?}",
                        session.identity().tick
                    );
                }
                source_route = Some(waypoints);
                route_index = 0;
                braking_for_cast = false;
            }
            let generation = compatibility
                .world_objects()
                .slot_generation(bee.source_entity_index);
            let velocity = if let Some((slot, prior_generation, position)) = previous_target {
                if slot == bee.source_entity_index && prior_generation == generation {
                    (
                        bee.position.x.wrapping_sub(position.x).cast_signed(),
                        bee.position.y.wrapping_sub(position.y).cast_signed(),
                    )
                } else {
                    (0, 0)
                }
            } else {
                let mut next = bee.position;
                crate::move_entity(&mut next, bee.yaw, 0, bee.actual_speed);
                (
                    next.x.wrapping_sub(bee.position.x).cast_signed(),
                    next.y.wrapping_sub(bee.position.y).cast_signed(),
                )
            };
            let tuning = session.backend().flight_binding.tuning();
            let capture_radius = public_bee_cast_capture_radius_for_test(state, &bee, tuning);
            if previous_target.is_some_and(|(slot, prior_generation, _)| {
                slot != bee.source_entity_index || prior_generation != generation
            }) {
                braking_for_cast = false;
            }
            if !braking_for_cast
                && source_route.is_none()
                && crate::distance_3d_wrapped(state.position, bee.position) <= capture_radius
            {
                braking_for_cast = false;
                if trace_navigation {
                    eprintln!(
                        "BEE_CLIMB_BRAKE tick={} player={:?} bee={:?}",
                        session.identity().tick,
                        state.position,
                        bee.position
                    );
                }
            }
            if braking_for_cast && !close && (state.target_speed, state.actual_speed) == (0, 0) {
                braking_for_cast = false;
            }
            let lead = public_bee_range_intercept_for_test(
                state.position,
                bee.position,
                velocity,
                tuning.max_forward_speed.unsigned_abs().into(),
                capture_radius,
                bee.action_window,
            );
            let mut destination = if braking_for_cast { bee.position } else { lead };
            let mut stop = braking_for_cast;
            if let Some(waypoints) = source_route.as_ref() {
                let mut waypoint = waypoints[route_index];
                let mut planar_player = state.position;
                planar_player.z = waypoint.z;
                let near = crate::distance_3d_wrapped(planar_player, waypoint) <= 384;
                let advanced = near && (state.target_speed, state.actual_speed) == (0, 0);
                if advanced {
                    route_index += 1;
                    if route_index == waypoints.len() {
                        source_route = None;
                    }
                }
                if let Some(waypoints) = source_route.as_ref() {
                    waypoint = waypoints[route_index];
                    // Follow the actual terrain component, not an absolute
                    // height beyond the source's terrain-relative envelope.
                    waypoint.z = crate::FlightWorld::ground_height(
                        compatibility.canonical_terrain(),
                        waypoint,
                    )
                    .wrapping_add(compatibility.profile().ground_clearance);
                    destination = waypoint;
                    stop = near && !advanced;
                    braking_for_cast = false;
                }
            }
            let command = public_bee_navigation_with_pursuit_goal_for_test(
                session,
                destination,
                stop,
                source_route.is_none(),
            );
            previous_target = Some((bee.source_entity_index, generation, bee.position));
            step_public_bee_command_for_test(session, command, terminal_rows);
        }
        let _bee = aimed.unwrap_or_else(|| {
            let compatibility = session.backend().campaign.simulation();
            panic!(
                "ordinary public flight reaches a current living final Bee within640 steps: state={:?} bee={:?}",
                compatibility.state,
                compatibility.world_objects().bee_creatures().iter().find(|bee| bee.authored_index() == Some(authored_index)),
            );
        });
        let compatibility = session.backend().campaign.simulation();
        let state = compatibility.state;
        let player = state.entity_index;
        let before = compatibility
            .world_objects()
            .bee_creatures()
            .iter()
            .map(|bee| {
                (
                    bee.authored_index(),
                    bee.source_entity_index,
                    compatibility
                        .world_objects()
                        .slot_generation(bee.source_entity_index),
                    bee.life,
                )
            })
            .collect::<Vec<_>>();
        let (launches, births, mut paid) = step_public_bee_command_with_shot_trace_for_test(
            session,
            selected_shot.expect("navigation admits an actual source hit forecast"),
            terminal_rows,
            Some((holder_index, cost)),
        );
        let mut player_launches = launches.into_iter().filter_map(|(slot, generation, owner)|
            (owner == player).then_some((slot, generation))).collect::<BTreeSet<_>>();
        let mut player_impacts = births.into_iter().filter_map(|(slot, generation, parent, parent_generation, owner)|
            (owner == player).then_some((slot, generation, parent, parent_generation))).collect::<Vec<_>>();
        let mut receipts = Vec::new();
        for _ in 0..=24 {
            let economy = session.backend().campaign.simulation().world_objects();
            for (authored, slot, generation, life) in &before {
                if let Some(current) = economy.bee_creatures().iter().find(|row| {
                    row.source_entity_index == *slot
                        && economy.slot_generation(*slot) == *generation
                        && row.life == life.wrapping_sub(250)
                        && row.damage_attacker_entity_index == player
                }) {
                    if !receipts
                        .iter()
                        .any(|receipt: &BeeFireballDamageReceipt| receipt.source_slot == *slot)
                    {
                        receipts.push(BeeFireballDamageReceipt {
                            authored_index: authored.expect("final Bee authored row"),
                            source_slot: *slot,
                            generation: *generation,
                            life_before: *life,
                            life_after: current.life,
                        });
                    }
                }
            }
            if !receipts.is_empty() {
                assert!(
                    paid && player_impacts.iter().any(|(_, _, parent, generation)|
                        player_launches.contains(&(*parent, *generation))),
                    "damage needs the paid holder and an exact player flyer/impact source birth: paid={paid}, launches={player_launches:?}, impacts={player_impacts:?}"
                );
                if trace_navigation {
                    let compatibility = session.backend().campaign.simulation();
                    eprintln!(
                        "BEE_EXCHANGE_HIT tick={} requested={} life={} mailbox={:?} receipts={:?}",
                        session.identity().tick,
                        authored_index,
                        compatibility.shared_spells().player_entity().life,
                        level_three_player_raw_mailbox_for_test(compatibility),
                        receipts
                    );
                }
                return receipts;
            }
            let command =
                public_bee_escape_command_for_test(session.backend().campaign.simulation());
            let (launches, births, charged) = step_public_bee_command_with_shot_trace_for_test(
                session, command, terminal_rows, Some((holder_index, cost)),
            );
            paid |= charged;
            player_launches.extend(launches.into_iter().filter_map(|(slot, generation, owner)|
                (owner == player).then_some((slot, generation))));
            player_impacts.extend(births.into_iter().filter_map(|(slot, generation, parent, parent_generation, owner)|
                (owner == player).then_some((slot, generation, parent, parent_generation))));
        }
        assert!(
            !player_launches.is_empty(),
            "the ordinary final Bee Fireball request must construct its source flyer"
        );
        receipts
    }

    pub(crate) fn complete_real_level_one_castle_route_to_group_six(
        mut session: &mut GameSession<Mc2CampaignBackend>,
    ) {
        const RESET_WORLD_MANA: i32 = 19_577;
        const ARCHER_ROWS: [u16; 4] = [101, 102, 103, 106];
        const CASTLE_PICKUP_RECORD: u16 = 31;
        const CASTLE_FAMILY: u8 = 2;
        const GROUP_SIX_ROWS: &[u16] = &[108, 134, 135, 154, 189, 193];

        #[derive(Clone, Copy, Debug)]
        struct SphereOccurrence {
            slot: u16,
            generation: u32,
            producer_slot: u16,
            mana: i32,
        }

        assert_eq!(
            session
                .backend()
                .package_campaign
                .simulation()
                .world_objects()
                .owner_mana_global(),
            RESET_WORLD_MANA,
            "the qualified reset package fixes the world mana baseline"
        );

        let castle_id = SemanticId::parse("spell.castle").unwrap();
        let fireball_id = SemanticId::parse("spell.fireball").unwrap();
        let possession_id = SemanticId::parse("spell.possession").unwrap();
        let player_entity = session.backend().campaign.simulation().state.entity_index;

        let goat_source_slots = session
            .backend()
            .package_campaign
            .simulation()
            .goats()
            .iter()
            .filter(|goat| goat.mana == 300)
            .map(|goat| goat.entity_index)
            .collect::<BTreeSet<_>>();
        // The reset roster and full event chronology include ambient Goat
        // deaths during Archer flight, claiming and Castle transfer.
        let mut goat_event_cursor = 0;
        // Event indices bind births even after numeric sphere-slot reuse;
        // current carrier selection below separately binds its generation.
        let mut seen_goat_occurrences = BTreeSet::new();
        let capture_goat_occurrences =
            |session: &GameSession<Mc2CampaignBackend>,
             event_cursor: &mut usize,
             seen: &mut BTreeSet<(usize, u16, u16)>| {
                let economy = session.backend().campaign.simulation().world_objects();
                let event_end = economy.events().len();
                for (offset, event) in economy.events()[*event_cursor..event_end]
                    .iter()
                    .enumerate()
                {
                    let crate::native_world::EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana: 300,
                    } = *event
                    else {
                        continue;
                    };
                    let slot = u16::try_from(sphere_id).expect("Goat sphere id fits its slot");
                    record_qualified_level_one_goat_birth(
                        &goat_source_slots,
                        seen,
                        *event_cursor + offset,
                        source_entity_index,
                        slot,
                    )
                    .expect("one birth receipt per qualified reset Goat");
                }
                *event_cursor = event_end;
            };

        // Source 60F00 counts both class-5 bodies and model-39 spheres.
        // The reset already includes the Goats. Group 3 adds four Archers,
        // and a death transfers each body's mana to its sphere.
        let world_mana_after_archer_group =
            RESET_WORLD_MANA + 500 * i32::try_from(ARCHER_ROWS.len()).expect("four Archers fit i32");
        capture_goat_occurrences(session, &mut goat_event_cursor, &mut seen_goat_occurrences);

        let step_toward = |session: &mut GameSession<Mc2CampaignBackend>,
                           target: crate::Position| {
            let state = session.backend().campaign.simulation().state;
            let desired = i16::try_from(crate::heading_for_positions(state.position, target))
                .expect("source heading is 11-bit");
            let correction = crate::turn_toward(state.yaw, desired, 127);
            session
                .step(
                    guard(session),
                    GameCommand {
                        longitudinal: LongitudinalControl::Accelerate,
                        roll_axis: correction.clamp(-24, 24) as i8,
                        pitch_axis: -127,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
        };
        let stage_position = |session: &GameSession<Mc2CampaignBackend>, stage_index: usize| {
            let compatibility = session.backend().campaign.simulation();
            let stage = &compatibility.runtime().stages[stage_index];
            crate::Position {
                x: stage.axis_x.cast_unsigned(),
                y: stage.axis_y.cast_unsigned(),
                z: compatibility.state.position.z,
            }
        };
        let new_sphere_occurrence = |session: &GameSession<Mc2CampaignBackend>,
                                     event_start: usize,
                                     producer_slot: u16,
                                     expected_mana: i32| {
            let economy = session.backend().campaign.simulation().world_objects();
            economy.events()[event_start..]
                .iter()
                .find_map(|event| match event {
                    crate::native_world::EconomyEvent::ManaSphereSpawned {
                        sphere_id,
                        source_entity_index,
                        mana,
                    } if *source_entity_index == producer_slot && *mana == expected_mana => {
                        let slot = u16::try_from(*sphere_id).ok()?;
                        let sphere = economy.spheres().iter().find(|sphere| {
                            sphere.active
                                && !sphere.pending_delete
                                && sphere.source_entity_index == slot
                                && sphere.id == *sphere_id
                                && sphere.mana == *mana
                        })?;
                        Some(SphereOccurrence {
                            slot,
                            generation: economy.slot_generation(slot),
                            producer_slot,
                            mana: sphere.mana,
                        })
                    }
                    _ => None,
                })
        };
        let kill_archer_with_fireballs =
            |session: &mut GameSession<Mc2CampaignBackend>, source_slot: u16| {
                let event_start = session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .events()
                    .len();
                for _ in 0..16 {
                    let archer = session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .authored_class5()
                        .iter()
                        .find(|source| source.source_entity_index == source_slot)
                        .copied();
                    let Some(archer) = archer else {
                        break;
                    };
                    if archer.life < 0 {
                        break;
                    }
                    for _ in 0..640 {
                        let compatibility = session.backend().campaign.simulation();
                        let archer = compatibility
                            .world_objects()
                            .authored_class5()
                            .iter()
                            .find(|source| source.source_entity_index == source_slot)
                            .copied()
                            .expect("package Archer remains live while approaching");
                        let state = compatibility.state;
                        let dx = i32::from(
                            archer
                                .position
                                .x
                                .wrapping_sub(state.position.x)
                                .cast_signed(),
                        );
                        let dy = i32::from(
                            archer
                                .position
                                .y
                                .wrapping_sub(state.position.y)
                                .cast_signed(),
                        );
                        if crate::legacy_sqrt(
                            dx.wrapping_mul(dx)
                                .wrapping_add(dy.wrapping_mul(dy))
                                .cast_unsigned(),
                        ) <= 3_500
                        {
                            break;
                        }
                        let desired = i16::try_from(crate::heading_for_positions(
                            state.position,
                            archer.position,
                        ))
                        .expect("source heading is 11-bit");
                        let correction = crate::turn_toward(state.yaw, desired, 127);
                        session
                            .step(
                                guard(session),
                                GameCommand {
                                    longitudinal: LongitudinalControl::Accelerate,
                                    roll_axis: correction.clamp(-24, 24) as i8,
                                    pitch_axis: -127,
                                    ..GameCommand::default()
                                },
                            )
                            .unwrap();
                    }
                    let (aim_yaw, aim_pitch, state_yaw, display_pitch) = {
                        let compatibility = session.backend().campaign.simulation();
                        let archer = compatibility
                            .world_objects()
                            .authored_class5()
                            .iter()
                            .find(|source| source.source_entity_index == source_slot)
                            .copied()
                            .expect("package Archer remains live before Fireball cast");
                        let state = compatibility.state;
                        let direction_bits =
                            compatibility.shared_spells().player_entity().control_flags & 0x0300;
                        let mut launch = state.position;
                        let hand_yaw = if direction_bits & 0x0100 != 0 {
                            Some(state.yaw.wrapping_sub(512))
                        } else if direction_bits & 0x0200 != 0 {
                            Some(state.yaw.wrapping_add(512))
                        } else {
                            None
                        };
                        if let Some(hand_yaw) = hand_yaw {
                            crate::move_entity(&mut launch, hand_yaw, 0, 256);
                            if crate::FlightWorld::ground_height(
                                compatibility.canonical_terrain(),
                                launch,
                            ) > launch.z
                            {
                                launch = state.position;
                            }
                        }
                        launch.z = launch.z.wrapping_add(state.entity_fov);
                        let mut target = archer.position;
                        target.z = target.z.wrapping_sub(
                            crate::spells::fireball::FIREBALL_COLLISION_VERTICAL_OFFSET,
                        );
                        let (yaw, pitch) =
                            crate::combat::projectile::projectile_guidance_angles(launch, target);
                        (yaw, pitch, state.yaw, state.display_pitch)
                    };
                    session
                        .step(
                            guard(session),
                            GameCommand {
                                select_spell: Some(fireball_id.clone()),
                                cast_selected: true,
                                look_yaw: aim_yaw.wrapping_sub(state_yaw),
                                look_pitch: aim_pitch.wrapping_sub(display_pitch),
                                ..GameCommand::default()
                            },
                        )
                        .unwrap();
                    for _ in 0..48 {
                        if let Some(occurrence) =
                            new_sphere_occurrence(session, event_start, source_slot, 500)
                        {
                            return occurrence;
                        }
                        session
                            .step(guard(session), GameCommand::default())
                            .unwrap();
                    }
                }
                panic!("ordinary commanded Fireballs did not kill Archer slot {source_slot}");
            };
        let claim_real_sphere = |session: &mut GameSession<Mc2CampaignBackend>,
                                 mut occurrence: SphereOccurrence,
                                 reselect_current_neutral: bool| {
            let mut sphere_slot = occurrence.slot;
            for _ in 0..128 {
                let economy = session.backend().campaign.simulation().world_objects();
                assert_eq!(
                    economy.slot_generation(sphere_slot),
                    occurrence.generation,
                    "sphere slot {sphere_slot} was reused after producer {}",
                    occurrence.producer_slot
                );
                let settled = economy
                    .spheres()
                    .iter()
                    .find(|sphere| {
                        sphere.source_entity_index == sphere_slot
                            && sphere.id == u32::from(sphere_slot)
                            && sphere.mana == occurrence.mana
                    })
                    .is_some_and(|sphere| sphere.vertical_velocity == 0);
                if settled {
                    break;
                }
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            let event_start = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .len();
            session
                .step(
                    guard(session),
                    GameCommand {
                        select_spell: Some(possession_id.clone()),
                        ..GameCommand::default()
                    },
                )
                .unwrap();
            if reselect_current_neutral {
                let economy = session.backend().campaign.simulation().world_objects();
                let mut neutral = economy
                    .spheres()
                    .iter()
                    .filter(|sphere| {
                        sphere.active
                            && !sphere.pending_delete
                            && sphere.owner_entity_index == 0
                            && sphere.player_entity_index == 0
                    })
                    .copied()
                    .collect::<Vec<_>>();
                neutral.sort_unstable_by_key(|sphere| sphere.source_entity_index);
                let sphere = *neutral
                    .first()
                    .expect("one current neutral sphere remains before cast");
                sphere_slot = sphere.source_entity_index;
                occurrence = SphereOccurrence {
                    slot: sphere_slot,
                    generation: economy.slot_generation(sphere_slot),
                    producer_slot: occurrence.producer_slot,
                    mana: sphere.mana,
                };
            }
            let (sphere_position, target_top, player_yaw, player_fov, player_speed, aim_yaw_offset) = {
                let compatibility = session.backend().campaign.simulation();
                assert_eq!(
                    compatibility.world_objects().slot_generation(sphere_slot),
                    occurrence.generation,
                    "the cast boundary must retain the selected current occupant"
                );
                let sphere = compatibility
                    .world_objects()
                    .spheres()
                    .iter()
                    .find(|sphere| sphere.source_entity_index == sphere_slot)
                    .filter(|sphere| {
                        sphere.active
                            && !sphere.pending_delete
                            && sphere.id == u32::from(sphere_slot)
                            && sphere.mana == occurrence.mana
                            && sphere.owner_entity_index == 0
                            && sphere.player_entity_index == 0
                    })
                    .expect("current death-sphere carrier remains neutral before cast");
                (
                    sphere.position,
                    compatibility
                        .possession_guidance_target_top_for_test(sphere_slot)
                        .expect("current death sphere has an exact source guidance top"),
                    compatibility.state.yaw,
                    compatibility.state.entity_fov,
                    compatibility.state.actual_speed,
                    compatibility
                        .shared_spells()
                        .beyond_sight_auxiliary()
                        .next_entity,
                )
            };
            let mut possession_cast_position = sphere_position;
            crate::move_entity(
                &mut possession_cast_position,
                player_yaw.wrapping_add(1_024),
                0,
                crate::spells::possession::POSSESSION_PROJECTILE_SPEED.wrapping_add(player_speed),
            );
            let mut launch_position = possession_cast_position;
            launch_position.z = launch_position.z.wrapping_add(player_fov);
            let (launch_yaw, launch_pitch) =
                crate::combat::projectile::projectile_guidance_angles(launch_position, target_top);
            // The ordinary selected cast launches 256 units to the left of
            // the parent, whose yaw excludes the retained auxiliary aim.
            // Invert that displacement so this source-speed forecast starts
            // at the same origin as the real holder constructor.
            let hand_yaw = launch_yaw.wrapping_sub(aim_yaw_offset).wrapping_sub(512);
            crate::move_entity(
                &mut possession_cast_position,
                hand_yaw.wrapping_add(1_024),
                0,
                256,
            );
            let compatibility = session.backend_mut().campaign.simulation_mut();
            compatibility
                .set_entity_position(player_entity, possession_cast_position)
                .unwrap();
            compatibility.set_level2_player_aim_for_test(launch_yaw, launch_pitch);
            session
                .step(
                    guard(session),
                    GameCommand {
                        cast_selected: true,
                        ..GameCommand::default()
                    },
                )
                .unwrap();
            let mut saw_projectile = false;
            let mut saw_effect = false;
            let mut claimed_slot = None;
            for _ in 0..32 {
                let economy = session.backend().campaign.simulation().world_objects();
                saw_projectile |= !economy.possession_projectiles().is_empty();
                saw_effect |= !economy.possession_effects().is_empty();
                let live_claim = economy
                    .spheres()
                    .iter()
                    .find(|sphere| {
                        sphere.active
                            && !sphere.pending_delete
                            && sphere.source_entity_index == sphere_slot
                            && sphere.owner_entity_index == player_entity
                    })
                    .map(|sphere| sphere.source_entity_index);
                let new_events = &economy.events()[event_start..];
                let claim_index = new_events.iter().position(|event| {
                    matches!(
                        event,
                        crate::native_world::EconomyEvent::ManaSphereClaimed {
                            sphere_id,
                            owner_entity_index,
                        } if *sphere_id == u32::from(sphere_slot)
                            && *owner_entity_index == player_entity
                    )
                });
                let handoff = claim_index.and_then(|claim_index| {
                    new_events
                        .iter()
                        .enumerate()
                        .skip(claim_index + 1)
                        .find_map(|(_, event)| {
                            match event {
                            crate::native_world::EconomyEvent::ManaSphereCollected {
                                sphere_id,
                                carrier_id,
                                mana,
                            } if *sphere_id == u32::from(sphere_slot)
                                && *mana == occurrence.mana => {
                                let castle = economy
                                    .castle()
                                    .filter(|castle| {
                                        u32::from(castle.source_entity_index) == *carrier_id
                                            && castle.mana >= occurrence.mana
                                    })
                                        .expect(
                                            "same-pass root handoff is carried by the live Castle",
                                        );
                                    Some(castle.source_entity_index)
                                }
                                crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                                defender_slot,
                                sphere_id,
                                mana,
                            } if *sphere_id == u32::from(sphere_slot)
                                && *mana == occurrence.mana => {
                                    let child = economy
                                        .castle_children()
                                        .iter()
                                        .find(|child| {
                                            child.active
                                                && child.source_entity_index == *defender_slot
                                                && child.source_class == 3
                                                && child.model == 3
                                                && child.action == 9
                                                && child.player_entity_index == player_entity
                                                && child.mana >= occurrence.mana
                                        })
                                        .expect(
                                            "same-pass defender handoff retains owner and mana",
                                        );
                                    Some(child.source_entity_index)
                                }
                                _ => None,
                            }
                        })
                });
                if claim_index.is_some() && (live_claim.is_some() || handoff.is_some()) {
                    assert!(
                        economy.carriers().is_empty(),
                        "stage one must not recreate the removed duplicate mana carrier"
                    );
                    claimed_slot = Some(sphere_slot);
                }
                if claimed_slot.is_some() {
                    break;
                }
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            let claimed_slot = claimed_slot.unwrap_or_else(|| {
                panic!(
                    "ordinary Possession aimed at sphere {sphere_slot} claimed no neutral model-39 row; saw_projectile={saw_projectile}, saw_effect={saw_effect}, spheres={:?}",
                    session
                        .backend()
                        .campaign
                        .simulation()
                        .world_objects()
                        .events()
                )
            });
            if let Some(sphere) = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .spheres()
                .iter()
                .find(|sphere| sphere.source_entity_index == claimed_slot)
            {
                assert_eq!(
                    (sphere.owner_entity_index, sphere.player_entity_index),
                    (player_entity, player_entity),
                    "ordinary Possession synchronizes the claimed sphere's semantic owner and raw player relation"
                );
            }
            for _ in 0..32 {
                let economy = session.backend().campaign.simulation().world_objects();
                if economy.possession_projectiles().is_empty()
                    && economy.possession_effects().is_empty()
                {
                    break;
                }
                session
                    .step(guard(session), GameCommand::default())
                    .unwrap();
            }
            let economy = session.backend().campaign.simulation().world_objects();
            assert!(
                economy.possession_projectiles().is_empty()
                    && economy.possession_effects().is_empty(),
                "Possession projectile/effect cleanup must finish before the next target"
            );
            occurrence
        };

        for stage_index in 0..=1 {
            let target = stage_position(&session, stage_index);
            for _ in 0..512 {
                if session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                    [stage_index]
                    == 2
                {
                    break;
                }
                step_toward(&mut session, target);
            }
            assert_eq!(
                session.backend().campaign.simulation().runtime().objectives[0].stage_selectors
                    [stage_index],
                2,
                "ordinary player flight must complete prerequisite waypoint {stage_index}"
            );
        }

        for _ in 0..4 {
            let authored_archers = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .filter(|row| ARCHER_ROWS.contains(&row.authored_index))
                .count();
            if authored_archers == ARCHER_ROWS.len() {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_class5()
                .iter()
                .filter(|row| ARCHER_ROWS.contains(&row.authored_index))
                .map(|row| row.authored_index)
                .collect::<Vec<_>>(),
            ARCHER_ROWS,
            "the following-pass row-99 producer must construct the four package Archers"
        );
        let castle_cast_aim = {
            let state = session.backend().campaign.simulation().state;
            (state.yaw, state.display_pitch)
        };

        let rejected_tick = session.identity().tick;
        let rejected_hash = session.backend().campaign.state_hash();
        let rejected = session.step(
            guard(&session),
            GameCommand {
                select_spell: Some(castle_id.clone()),
                ..GameCommand::default()
            },
        );
        assert!(matches!(
            rejected,
            Err(crate::game_session::GameSessionError::Backend(
                CampaignBackendError::StepRejected { .. }
            ))
        ));
        assert_eq!(session.identity().tick, rejected_tick);
        assert_eq!(session.backend().campaign.state_hash(), rejected_hash);
        let castle_pickup = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .spell_pickups()
            .iter()
            .find(|pickup| pickup.authored_index == CASTLE_PICKUP_RECORD)
            .copied()
            .expect("group 1 Castle pickup is live before acquisition");

        // Start one package Archer's typed damage/death callback. The
        // ordinary Castle is built below before any later Archer dies, so
        // every Possession cast sees exactly one neutral model-39 row.
        let archers = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_class5()
            .iter()
            .filter(|source| ARCHER_ROWS.contains(&source.authored_index))
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(archers.len(), ARCHER_ROWS.len());
        assert!(archers.iter().all(|archer| archer.mana == 500));
        let first_archer = archers.first().expect("one package Archer");
        let first_archer_sphere =
            kill_archer_with_fireballs(&mut session, first_archer.source_entity_index);
        let mut mana_sphere_slots = vec![first_archer_sphere.slot];
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        capture_goat_occurrences(session, &mut goat_event_cursor, &mut seen_goat_occurrences);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .owner_mana_global(),
            world_mana_after_archer_group,
            "the first Archer death preserves its 500 mana alongside the three living Archers"
        );
        let pickup_slot = castle_pickup.source_entity_index;
        if session.backend().campaign.simulation().players()[0].enabled_spell_holders
            [usize::from(CASTLE_FAMILY)]
            != pickup_slot
        {
            session
                .backend_mut()
                .campaign
                .simulation_mut()
                .set_entity_position(player_entity, castle_pickup.position)
                .unwrap();
            for _ in 0..4 {
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
                if session.backend().campaign.events().iter().any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::SpellAcquisition {
                            source_slot,
                            family: CASTLE_FAMILY,
                            result: Some(_),
                            ..
                        } if *source_slot == pickup_slot
                    )
                }) {
                    break;
                }
            }
        }
        assert_eq!(
            session.backend().campaign.simulation().players()[0].enabled_spell_holders
                [usize::from(CASTLE_FAMILY)],
            pickup_slot
        );

        // Position only at the existing production placement predicate
        // boundary. The test does not mutate terrain or Castle state.
        let cast_site = {
            let compatibility = session.backend().campaign.simulation();
            let terrain = compatibility.canonical_terrain();
            (16_u8..240)
                .flat_map(|y| (16_u8..240).map(move |x| (x, y)))
                .find_map(|(x, y)| {
                    (0..8_u8)
                        .all(|row| {
                            (0..8_u8).all(|column| {
                                terrain
                                    .angle_flags(crate::Tile {
                                        x: x - 8 + column,
                                        y: y - 8 + row,
                                    })
                                    .cast_signed()
                                    >= 0
                            })
                        })
                        .then(|| {
                            let mut position = crate::Position {
                                x: (u16::from(x) << 8) + 128,
                                y: (u16::from(y) << 8) + 128,
                                z: 0,
                            };
                            position.z = terrain.ground_height(position).wrapping_add(256);
                            position
                        })
                })
                .expect("qualified Level 1 terrain contains a valid Castle footprint")
        };
        let compatibility = session.backend_mut().campaign.simulation_mut();
        compatibility
            .set_entity_position(player_entity, cast_site)
            .unwrap();
        compatibility.set_level2_player_aim_for_test(castle_cast_aim.0, castle_cast_aim.1);

        session
            .step(
                guard(&session),
                GameCommand {
                    select_spell: Some(castle_id),
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let compatibility = session.backend().campaign.simulation();
        assert_eq!(
            compatibility.shared_spells().players()[0].selected_spell_ui_index,
            2
        );
        session
            .step(
                guard(&session),
                GameCommand {
                    cast_selected: true,
                    ..GameCommand::default()
                },
            )
            .unwrap();
        let mut saw_castle_projectile = false;
        for _ in 0..64 {
            saw_castle_projectile |= session
                .backend()
                .campaign
                .simulation()
                .dispatch_events()
                .iter()
                .any(|event| {
                    matches!(
                        event,
                        Mc2DispatchEvent::DynamicArena {
                            kind: crate::native_world::ArenaObjectKind::CastleProjectile,
                            ..
                        }
                    )
                });
            let economy = session.backend().campaign.simulation().world_objects();
            if economy.castle().is_some_and(|castle| {
                castle.level == 1
                    && economy.player_castle_entity_index() == castle.source_entity_index
            }) {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
        }
        assert!(
            saw_castle_projectile,
            "the semantic selection command must feed the ordinary Castle holder callback"
        );
        let castle_slot = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .castle()
            .map(|castle| castle.source_entity_index)
            .expect("the ordinary Castle projectile collision constructs a Castle root");
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .player_castle_entity_index(),
            castle_slot
        );

        let deposit_claimed_sphere =
            |session: &mut GameSession<Mc2CampaignBackend>,
             occurrence: SphereOccurrence,
             expected_mana: i32,
             goat_event_cursor: &mut usize,
             seen_goat_occurrences: &mut BTreeSet<(usize, u16, u16)>| {
                capture_goat_occurrences(session, goat_event_cursor, seen_goat_occurrences);
                let sphere_slot = occurrence.slot;
                let positions = {
                    let economy = session.backend().campaign.simulation().world_objects();
                    let castle = economy
                        .castle()
                        .expect("Castle remains live before mana collection");
                    if castle.mana == expected_mana
                        && !economy.spheres().iter().any(|sphere| {
                            sphere.source_entity_index == sphere_slot
                                && sphere.active
                                && !sphere.pending_delete
                        })
                    {
                        None
                    } else {
                        let source_position = economy
                        .spheres()
                        .iter()
                        .find(|sphere| sphere.source_entity_index == sphere_slot)
                        .map(|sphere| sphere.position)
                        .or_else(|| {
                            economy.events().iter().rev().find_map(|event| match event {
                                crate::native_world::EconomyEvent::CastleDefenderCollectedSphere {
                                    defender_slot,
                                    sphere_id,
                                    mana,
                                } if *sphere_id == u32::from(sphere_slot)
                                    && *mana == occurrence.mana => economy
                                    .castle_children()
                                    .iter()
                                    .find(|child| child.source_entity_index == *defender_slot)
                                    .map(|child| child.position),
                                _ => None,
                            })
                        })
                        .expect("claimed sphere or its defender carrier remains live before deposit");
                        Some((source_position, castle.position))
                    }
                };
                if let Some((sphere_position, castle_position)) = positions {
                    let dx = i32::from(
                        sphere_position
                            .x
                            .wrapping_sub(castle_position.x)
                            .cast_signed(),
                    );
                    let dy = i32::from(
                        sphere_position
                            .y
                            .wrapping_sub(castle_position.y)
                            .cast_signed(),
                    );
                    let distance = crate::legacy_sqrt(
                        dx.wrapping_mul(dx)
                            .wrapping_add(dy.wrapping_mul(dy))
                            .cast_unsigned(),
                    );
                    let bound = usize::try_from(distance.saturating_mul(2) / 48)
                        .unwrap_or(usize::MAX)
                        .saturating_add(192);
                    for _ in 0..bound {
                        let economy = session.backend().campaign.simulation().world_objects();
                        let deposited = economy
                            .castle()
                            .is_some_and(|castle| castle.mana == expected_mana);
                        let reclaimed = !economy.spheres().iter().any(|sphere| {
                            sphere.source_entity_index == sphere_slot
                                && economy.slot_generation(sphere_slot) == occurrence.generation
                                && sphere.active
                                && !sphere.pending_delete
                        });
                        if deposited && reclaimed {
                            break;
                        }
                        session
                            .step(guard(session), GameCommand::default())
                            .unwrap();
                        capture_goat_occurrences(session, goat_event_cursor, seen_goat_occurrences);
                    }
                }
                let economy = session.backend().campaign.simulation().world_objects();
                assert_eq!(
                    economy.castle().map(|castle| castle.mana),
                    Some(expected_mana),
                    "claimed sphere {sphere_slot} must deposit exactly once"
                );
                assert_eq!(
                    economy.owner_mana_global(),
                    world_mana_after_archer_group,
                    "sphere-to-Castle transfer conserves world mana"
                );
                assert!(
                    !economy.spheres().iter().any(|sphere| {
                        sphere.source_entity_index == sphere_slot
                            && economy.slot_generation(sphere_slot) == occurrence.generation
                            && sphere.active
                            && !sphere.pending_delete
                    }),
                    "deposited sphere {sphere_slot} must finish ordinary reclaim"
                );
            };

        let mut expected_castle_mana = 0;
        let claimed_occurrence = claim_real_sphere(&mut session, first_archer_sphere, false);
        assert_eq!(claimed_occurrence.slot, first_archer_sphere.slot);
        expected_castle_mana += first_archer_sphere.mana;
        deposit_claimed_sphere(
            &mut session,
            first_archer_sphere,
            expected_castle_mana,
            &mut goat_event_cursor,
            &mut seen_goat_occurrences,
        );

        for archer in archers.iter().skip(1) {
            let occurrence = kill_archer_with_fireballs(&mut session, archer.source_entity_index);
            let sphere_slot = occurrence.slot;
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            capture_goat_occurrences(session, &mut goat_event_cursor, &mut seen_goat_occurrences);
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .world_objects()
                    .owner_mana_global(),
                world_mana_after_archer_group,
                "each Archer sphere replaces one exact 500-mana body"
            );
            let claimed_occurrence = claim_real_sphere(&mut session, occurrence, false);
            assert_eq!(
                claimed_occurrence.slot, sphere_slot,
                "sequential Archer death leaves one neutral sphere target"
            );
            expected_castle_mana += occurrence.mana;
            deposit_claimed_sphere(
                &mut session,
                occurrence,
                expected_castle_mana,
                &mut goat_event_cursor,
                &mut seen_goat_occurrences,
            );
            mana_sphere_slots.push(claimed_occurrence.slot);
        }
        assert_eq!(mana_sphere_slots.len(), ARCHER_ROWS.len());
        assert_eq!(expected_castle_mana, 2_000);
        assert_eq!(
            session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .owner_mana_global(),
            world_mana_after_archer_group
        );

        for _ in 0..24 {
            if session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .authored_model32()
                .iter()
                .any(|row| row.authored_index == 190)
            {
                break;
            }
            session
                .step(guard(&session), GameCommand::default())
                .unwrap();
            capture_goat_occurrences(&session, &mut goat_event_cursor, &mut seen_goat_occurrences);
        }
        let row190_slot = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .authored_model32()
            .iter()
            .find(|row| row.authored_index == 190)
            .map(|row| row.source_entity_index)
            .expect("the ordinary Archer objective route materializes row 190");
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[3],
            1,
            "row 190 waits on the package Castle-mana objective"
        );

        // Consume every current package Goat death occurrence in source event
        // order. Background package combat may kill another Goat while a
        // prior sphere is being claimed or carried, so a fixed pulse count is
        // not the authoritative chronology.
        let castle_position = session
            .backend()
            .campaign
            .simulation()
            .world_objects()
            .castle()
            .expect("the ordinary Castle root remains live")
            .position;
        let mut deposited_goat_mana = 0_i32;
        loop {
            capture_goat_occurrences(&session, &mut goat_event_cursor, &mut seen_goat_occurrences);
            let distinct_deaths = i32::try_from(seen_goat_occurrences.len())
                .expect("package Goat occurrence census fits i32");
            let undeposited_goat_mana = 300 * distinct_deaths - deposited_goat_mana;
            if undeposited_goat_mana != 0 {
                let mut occurrence = None;
                for _ in 0..128 {
                    let economy = session.backend().campaign.simulation().world_objects();
                    let current_undeposited_goat_mana = 300
                        * i32::try_from(seen_goat_occurrences.len())
                            .expect("package Goat occurrence census fits i32")
                        - deposited_goat_mana;
                    let mut neutral = economy
                        .spheres()
                        .iter()
                        .filter(|sphere| {
                            sphere.active
                                && !sphere.pending_delete
                                && sphere.owner_entity_index == 0
                                && sphere.player_entity_index == 0
                        })
                        .copied()
                        .collect::<Vec<_>>();
                    neutral.sort_unstable_by_key(|sphere| sphere.source_entity_index);
                    assert_eq!(
                        neutral.iter().map(|sphere| sphere.mana).sum::<i32>(),
                        current_undeposited_goat_mana,
                        "the current neutral census must conserve all undeposited Goat receipts"
                    );
                    let sphere = *neutral
                        .first()
                        .expect("undeposited Goat mana has one current neutral carrier");
                    if sphere.vertical_velocity == 0 {
                        occurrence = Some(SphereOccurrence {
                            slot: sphere.source_entity_index,
                            generation: economy.slot_generation(sphere.source_entity_index),
                            producer_slot: 0,
                            mana: sphere.mana,
                        });
                        break;
                    }
                    session
                        .step(guard(&session), GameCommand::default())
                        .unwrap();
                    capture_goat_occurrences(
                        &session,
                        &mut goat_event_cursor,
                        &mut seen_goat_occurrences,
                    );
                }
                let occurrence =
                    occurrence.expect("a current neutral Goat bundle settles after merge/reclaim");
                let economy = session.backend().campaign.simulation().world_objects();
                assert_eq!(
                    economy.slot_generation(occurrence.slot),
                    occurrence.generation,
                    "queued Goat occurrence must still name its current occupant"
                );
                assert!(economy.spheres().iter().any(|sphere| {
                    sphere.active
                        && !sphere.pending_delete
                        && sphere.source_entity_index == occurrence.slot
                        && sphere.id == u32::from(occurrence.slot)
                        && sphere.mana == occurrence.mana
                        && sphere.owner_entity_index == 0
                        && sphere.player_entity_index == 0
                }));
                let occurrence = claim_real_sphere(&mut session, occurrence, true);
                capture_goat_occurrences(
                    &session,
                    &mut goat_event_cursor,
                    &mut seen_goat_occurrences,
                );
                expected_castle_mana += occurrence.mana;
                deposit_claimed_sphere(
                    &mut session,
                    occurrence,
                    expected_castle_mana,
                    &mut goat_event_cursor,
                    &mut seen_goat_occurrences,
                );
                capture_goat_occurrences(
                    &session,
                    &mut goat_event_cursor,
                    &mut seen_goat_occurrences,
                );
                deposited_goat_mana += occurrence.mana;
                let economy = session.backend().campaign.simulation().world_objects();
                assert_eq!(
                    economy.owner_mana_global(),
                    world_mana_after_archer_group,
                    "each distinct Goat sphere replaces one exact 300-mana body"
                );
                assert_eq!(
                    economy.castle().map(|castle| castle.mana),
                    Some(2_000 + deposited_goat_mana),
                    "each current Goat bundle deposits its exact merged payload once"
                );
                continue;
            }

            let (selector, percent) = {
                let compatibility = session.backend().campaign.simulation();
                let economy = compatibility.world_objects();
                (
                    compatibility.runtime().objectives[0].stage_selectors[3],
                    100_i32
                        * economy
                            .owner_mana_aggregate(player_entity)
                            .saturating_add(economy.castle().expect("Castle remains live").mana)
                        / economy.owner_mana_global(),
                )
            };
            if selector == 2 {
                break;
            }
            if !matches!(percent, 0..=14) {
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
                capture_goat_occurrences(
                    &session,
                    &mut goat_event_cursor,
                    &mut seen_goat_occurrences,
                );
                continue;
            }

            let goat = {
                let compatibility = session.backend().campaign.simulation();
                let mut candidates = compatibility
                    .goats()
                    .iter()
                    .filter(|goat| goat.active && goat.life >= 0 && goat.mana == 300)
                    .filter(|goat| {
                        compatibility.fireball_impact_goat_overlap_slots_for_test(
                            goat.position,
                            player_entity,
                            500,
                        ) == [goat.entity_index]
                    })
                    .cloned()
                    .map(|goat| {
                        let dx = i32::from(
                            goat.position
                                .x
                                .wrapping_sub(castle_position.x)
                                .cast_signed(),
                        );
                        let dy = i32::from(
                            goat.position
                                .y
                                .wrapping_sub(castle_position.y)
                                .cast_signed(),
                        );
                        (
                            crate::legacy_sqrt(
                                dx.wrapping_mul(dx)
                                    .wrapping_add(dy.wrapping_mul(dy))
                                    .cast_unsigned(),
                            ),
                            goat,
                        )
                    })
                    .collect::<Vec<_>>();
                candidates.sort_unstable_by_key(|(distance, goat)| (*distance, goat.entity_index));
                candidates
                    .into_iter()
                    .next()
                    .map(|(_, goat)| goat)
                    .expect("five isolated reset-live Goat producers remain available")
            };
            assert_eq!((goat.life, goat.mana), (600, 300));
            assert_eq!(
                session
                    .backend()
                    .campaign
                    .simulation()
                    .fireball_impact_goat_overlap_slots_for_test(
                        goat.position,
                        player_entity,
                        500,
                    ),
                [goat.entity_index],
                "the real class-10 pulse must target exactly the selected Goat"
            );
            let event_start = session
                .backend()
                .campaign
                .simulation()
                .world_objects()
                .events()
                .len();
            for _ in 0..2 {
                session
                    .backend_mut()
                    .campaign
                    .simulation_mut()
                    .apply_fireball_impact_to_firefly_for_test(goat.position, player_entity, 500);
            }
            for _ in 0..32 {
                session
                    .step(guard(&session), GameCommand::default())
                    .unwrap();
                capture_goat_occurrences(
                    &session,
                    &mut goat_event_cursor,
                    &mut seen_goat_occurrences,
                );
                if seen_goat_occurrences
                    .iter()
                    .any(|(_, source_slot, _)| *source_slot == goat.entity_index)
                {
                    break;
                }
            }
            assert!(
                session.backend().campaign.simulation().world_objects().events()[event_start..]
                    .iter()
                    .any(|event| matches!(
                        event,
                        crate::native_world::EconomyEvent::ManaSphereSpawned {
                            source_entity_index,
                            mana: 300,
                            ..
                        } if *source_entity_index == goat.entity_index
                    )),
                "isolated package Goat pulse must produce one queued occurrence"
            );
        }
        capture_goat_occurrences(&session, &mut goat_event_cursor, &mut seen_goat_occurrences);
        let economy = session.backend().campaign.simulation().world_objects();
        assert!(!economy.spheres().iter().any(|sphere| {
            sphere.active
                && !sphere.pending_delete
                && sphere.owner_entity_index == 0
                && sphere.player_entity_index == 0
        }));
        let distinct_deaths =
            i32::try_from(seen_goat_occurrences.len()).expect("Goat death census fits i32");
        assert_eq!(
            economy.castle().map(|castle| castle.mana),
            Some(2_000 + deposited_goat_mana),
            "every current Goat occurrence must be deposited"
        );
        assert_eq!(deposited_goat_mana, 300 * distinct_deaths);
        assert_eq!(
            economy.owner_mana_global(),
            world_mana_after_archer_group
        );
        let exact_percent = 100_i32 * (2_000 + deposited_goat_mana) / world_mana_after_archer_group;
        assert_eq!(
            100_i32
                * economy
                    .owner_mana_aggregate(player_entity)
                    .saturating_add(economy.castle().expect("Castle remains live").mana)
                / economy.owner_mana_global(),
            exact_percent,
            "the source objective quotient must use the exact live census"
        );
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[3],
            match exact_percent {
                0..=14 => 1,
                _ => 2,
            },
            "the package selector must follow the exact integer threshold"
        );
        assert_eq!(
            session.backend().campaign.simulation().runtime().objectives[0].stage_selectors[3],
            2
        );

        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert!(
            session
                .backend()
                .campaign
                .events()
                .iter()
                .any(|event| matches!(
                    event,
                    Mc2DispatchEvent::AuthoredGroupActivated {
                        source_slot,
                        group: 6,
                        authored_indices,
                        ..
                    } if *source_slot == row190_slot && authored_indices.as_ref() == GROUP_SIX_ROWS
                ))
        );
    }
