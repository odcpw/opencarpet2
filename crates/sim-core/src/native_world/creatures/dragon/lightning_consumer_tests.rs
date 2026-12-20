use super::*;

#[test]
fn tklom_imported_dragon_adoption_preserves_current_source_carriers() {
    let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
        || {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5",
            )
        },
        std::path::PathBuf::from,
    );
    let mut campaign = crate::campaign::CampaignSession::open(
        &package,
        crate::campaign::spec::CampaignSelection::ordinary(5).unwrap(),
    )
    .expect("the real T'Klom owner package opens");
    let player = campaign.simulation().state.entity_index;
    let slot = 2;
    let root_handle = campaign.simulation().source_arena().handle(slot).unwrap();
    assert_eq!(root_handle.generation, 0);
    // A selected arrived source contact is a real pending mailbox, not a
    // staged health or action change. Adoption must retain this packet.
    crate::native_world::area_damage::contact(
        campaign.simulation_mut().source_arena_mut(),
        None,
        slot,
        123,
        player,
    )
    .unwrap();
    let before = campaign.simulation();
    let raw = before.source_arena().entities().to_vec();
    let free = before.source_arena().free_source_slots().to_vec();
    let map = before.world_objects().map_chains().clone();
    let rng = before.cf07_rng_observation();
    let terrain = before.terrain_hash();
    let bounty =
        crate::native_world::area_damage::source_bounty(before.source_arena(), None, slot).unwrap();
    assert_eq!(bounty, (123, player));
    let mut body = Vec::new();
    let mut next = raw[usize::from(slot)].word_34();
    while next != 0 {
        body.push(before.source_arena().handle(next).unwrap());
        next = raw[usize::from(next)].word_34();
    }
    assert_eq!(body.len(), DRAGON_PART_COUNT);
    let mut expected_raw = raw.clone();
    for source_slot in std::iter::once(slot).chain(body.iter().map(|handle| handle.source_slot)) {
        let shadow = &mut expected_raw[usize::from(source_slot)];
        shadow.active = false;
        shadow.record[2] = 0;
    }
    let particles = before.session.definition.presentation.particles.clone();
    assert!(
        adopt_imported(
            campaign.simulation_mut().source_arena_mut(),
            slot,
            &particles
        )
        .unwrap()
    );
    let after = campaign.simulation();
    assert_eq!(
        after.source_arena().entities(),
        expected_raw.as_slice(),
        "only each transferred raw shadow's synthetic active marker changes"
    );
    assert_eq!(
        after.source_arena().free_source_slots(),
        free.as_slice(),
        "adoption is not an allocation"
    );
    assert_eq!(after.world_objects().map_chains(), &map);
    assert_eq!(after.cf07_rng_observation(), rng, "adoption draws no RNG");
    assert_eq!(after.terrain_hash(), terrain);
    assert_eq!(after.source_arena().handle(slot), Some(root_handle));
    assert_eq!(
        crate::native_world::area_damage::source_bounty(after.source_arena(), None, slot).unwrap(),
        bounty
    );
    let source = after
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    let initial = &raw[usize::from(slot)];
    assert_eq!(
        (
            source.life,
            source.max_life,
            source.mana,
            source.entity_rng,
            source.action,
            source.position,
            source.source_byte_3e
        ),
        (
            initial.life,
            initial.max_life,
            initial.mana,
            initial.entity_rng,
            initial.action,
            initial.position,
            initial.phase
        )
    );
    let runtime = after
        .world_objects()
        .authored_class5_runtime()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (
            runtime.pending_damage,
            source.pending_word_0x62,
            runtime.linked_head
        ),
        (123, player, body[0].source_slot)
    );
    let root = after
        .creature_identity_for_source_slot(slot)
        .expect("initial Dragon root identity");
    assert_eq!(
        (root.handle, root.origin, root.role),
        (
            root_handle,
            CreatureRootOrigin::InitialPackage,
            crate::campaign::source_arena::CreatureRuntimeRole::Root
        )
    );
    assert_eq!(
        after.source_arena().rebuilt_class5_model_slots()[0]
            .iter()
            .filter(|&&current| current == slot)
            .count(),
        1
    );
    let presentation = after.campaign_entity_presentations(0).unwrap();
    for handle in std::iter::once(&root_handle).chain(body.iter()) {
        assert_eq!(
            presentation
                .iter()
                .filter(|row| row.entity_index == handle.source_slot)
                .count(),
            1,
            "each current Dragon source occupant projects exactly once"
        );
    }
    let visible = presentation_candidates(after.source_arena());
    assert_eq!(visible.len(), DRAGON_PART_COUNT);
    let mut hidden = after.source_arena().clone();
    hidden
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == body[0].source_slot)
        .unwrap()
        .drawing_enabled = false;
    hidden
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == body[1].source_slot)
        .unwrap()
        .control_flags |= 1;
    let still_visible = presentation_candidates(&hidden);
    assert_eq!(still_visible.len(), DRAGON_PART_COUNT - 2);
    assert!(
        still_visible
            .iter()
            .all(|(slot, ..)| *slot != body[0].source_slot && *slot != body[1].source_slot),
        "draw-disable and source bit0 each suppress only the cloned body occupant"
    );
    for handle in body {
        assert_eq!(
            after.source_arena().handle(handle.source_slot),
            Some(handle)
        );
        let identity = after
            .creature_identity_for_source_slot(handle.source_slot)
            .expect("initial Dragon body identity");
        assert_eq!(
            (
                identity.handle,
                identity.root_slot,
                identity.origin,
                identity.role
            ),
            (
                handle,
                slot,
                CreatureRootOrigin::InitialPackage,
                crate::campaign::source_arena::CreatureRuntimeRole::MultipartPart
            )
        );
        let initial = &raw[usize::from(handle.source_slot)];
        let part = after
            .world_objects()
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == handle.source_slot)
            .unwrap();
        assert_eq!(
            (
                part.entity_id,
                part.entity_rng,
                part.life,
                part.max_life,
                part.mana,
                part.action,
                part.position,
                part.previous_entity_index,
                part.next_entity_index,
                part.particle_index,
                part.source_byte_3e
            ),
            (
                initial.source_id,
                initial.entity_rng,
                initial.life,
                initial.max_life,
                initial.mana,
                initial.action,
                initial.position,
                initial.word_32(),
                initial.word_34(),
                initial.particle_parameter_index.unwrap(),
                initial.phase
            )
        );
    }
    assert!(
        !adopt_imported(
            campaign.simulation_mut().source_arena_mut(),
            slot,
            &particles
        )
        .unwrap(),
        "the same generation cannot be adopted twice"
    );
}

#[test]
fn level_nine_authored_dragon_patrol_reaches_its_real_terminal() {
    let package = std::env::var_os("MC_LEVEL9_PACKAGE").map_or_else(
        || {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/ribbon-20261104-integration/group-zero-owner-package-v4/level9",
            )
        },
        std::path::PathBuf::from,
    );
    let mut campaign = crate::campaign::CampaignSession::open(
        &package,
        crate::campaign::spec::CampaignSelection::ordinary(9).unwrap(),
    )
    .unwrap_or_else(|error| panic!("Level9 package {}: {error}", package.display()));

    // Declare only the authored progression boundary and put the player
    // well away from the encounter. The Dragon and its route are not edited.
    let player = campaign.simulation().state.entity_index;
    let mut retreat = Position {
        x: 100 * 256,
        y: 100 * 256,
        z: 0,
    };
    retreat.z = campaign
        .simulation()
        .canonical_terrain()
        .ground_height(retreat)
        .wrapping_add(768);
    campaign
        .simulation_mut()
        .set_entity_position(player, retreat)
        .unwrap();
    campaign
        .simulation_mut()
        .activate_authored_group_prerequisite_for_test(18)
        .expect("Level9 authored progression admits group18");

    let source = *campaign
        .simulation()
        .world_objects()
        .authored_class5()
        .iter()
        .find(|row| row.active && row.authored_index == 403 && row.model == DRAGON_MODEL)
        .expect("group18 constructs the owner Dragon row403");
    let slot = source.source_entity_index;
    let generation = campaign
        .simulation()
        .source_arena()
        .handle(slot)
        .expect("authored Dragon occupies a live source generation");
    let stage = campaign.simulation().runtime().stage_variables[7];
    assert_eq!((stage.kind, stage.word_2 as u8), (1, 0));
    assert_eq!(
        stage.relation,
        RuntimeRelation::AxisScalar(13 * 256 | (35 * 256) << 16)
    );
    let state = campaign
        .simulation()
        .world_objects()
        .authored_dragons()
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (source.action, state.stage_var1, state.stage_var2),
        (7, 7, 1)
    );
    let body: Vec<_> = campaign
        .simulation()
        .world_objects()
        .authored_dragon_parts()
        .iter()
        .filter(|part| part.active && part.root_authored_index == 403)
        .map(|part| (part.source_entity_index, part.position))
        .collect();
    assert_eq!(
        body.len(),
        DRAGON_PART_COUNT,
        "the real constructor admits the whole body"
    );

    let mut moved = false;
    let mut body_moved = false;
    let mut last = None;
    let mut terminal = false;
    for turn in 0..4096 {
        campaign.step(crate::PlayerCommand::default(), 0);
        let simulation = campaign.simulation();
        assert!(
            simulation
                .dispatch_events()
                .iter()
                .all(|event| !matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
            "Level9 route source turn {turn}: {:?}",
            simulation.dispatch_events()
        );
        assert_eq!(
            simulation.source_arena().handle(slot),
            Some(generation),
            "the same Dragon remains in its original source generation"
        );
        let current = simulation
            .world_objects()
            .authored_class5()
            .iter()
            .find(|row| row.active && row.source_entity_index == slot)
            .expect("the authored Dragon remains live during its route");
        let state = simulation
            .world_objects()
            .authored_dragons()
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        moved |= current.position != source.position;
        body_moved |= simulation
            .world_objects()
            .authored_dragon_parts()
            .iter()
            .any(|part| {
                body.iter().any(|(body_slot, initial)| {
                    part.active
                        && part.source_entity_index == *body_slot
                        && part.position != *initial
                })
            });
        last = Some((
            turn,
            current.position,
            current.action,
            current.life,
            state.stage_var1,
            state.stage_var2,
            state.movement_blocked,
        ));
        if (state.stage_var1, state.stage_var2, current.action) == (0, 0, 1) {
            assert!(
                current.life >= 0 && current.drawing_enabled,
                "route termination retains the living Dragon: {last:?}"
            );
            terminal = true;
            break;
        }
    }
    assert!(
        moved && body_moved && terminal,
        "row403 and its real body must move before the natural patrol terminal: {last:?}"
    );
}

#[test]
fn dragon_boss_level25_natural_summon_and_expiry() {
    let package = std::env::var_os("MC_LEVEL25_PACKAGE").map_or_else(
        || {
            std::env::var_os("MC_ORDINARY_CAMPAIGN_PACKAGES").map_or_else(
                || {
                    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../../private/generated/mc-bhq10-owner-v3-level25-20261029")
                },
                |root| std::path::PathBuf::from(root).join("level25"),
            )
        },
        std::path::PathBuf::from,
    );
    let cache = std::env::var_os("MC_LEVEL25_ENVIRONMENT").map_or_else(
        || {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/dragon-bee-20261105-integration/current-level25-environment",
            )
        },
        std::path::PathBuf::from,
    );
    let assets = crate::day_indexed_frame::DayIndexedFrameAssets::load(&cache)
        .unwrap_or_else(|error| panic!("Level25 environment {}: {error}", cache.display()));
    let mut campaign = crate::campaign::CampaignSession::open_with_owner_cache(
        &package,
        &cache,
        crate::campaign::spec::CampaignSelection::ordinary(25).unwrap(),
    )
    .unwrap_or_else(|error| {
        panic!(
            "Level25 package {} with environment {} startup: {error}",
            package.display(),
            cache.display()
        )
    });
    campaign.step(crate::PlayerCommand::default(), 0);
    let errors: Vec<_> = campaign
        .simulation()
        .dispatch_events()
        .iter()
        .filter(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. }))
        .collect();
    assert!(errors.is_empty(), "Level25 first source turn: {errors:?}");

    // Declare arrival at the final encounter's authored progression
    // boundary. The source boss and every Dragon callback remain live.
    campaign
        .simulation_mut()
        .activate_authored_group_prerequisite_for_test(29)
        .expect("Level25 progression admits authored boss group29");
    let boss = campaign
        .simulation()
        .entities()
        .iter()
        .find(|row| row.active && row.class == 5 && row.model == 10 && !row.drawing_disabled())
        .expect("group29 constructs the actual boss")
        .index;
    let parent = campaign
        .simulation()
        .source_arena()
        .handle(boss)
        .expect("live boss generation");
    let player = campaign.simulation().state.entity_index;
    let boss_position = campaign.simulation().entities()[usize::from(boss)].position;
    // Place the player behind the retained initial view direction so the
    // normal camera faces the actual boss without assigning a boss field.
    let mut approach = boss_position;
    let yaw = campaign.simulation().state.yaw;
    crate::move_entity(&mut approach, yaw.wrapping_add(1024) & 2047, 0, 2048);
    approach.z = campaign
        .simulation()
        .canonical_terrain()
        .ground_height(approach)
        .wrapping_add(768);
    campaign
        .simulation_mut()
        .set_entity_position(player, approach)
        .unwrap();
    {
        // Controlled survival at the encounter boundary. The ordinary
        // starting life can be exhausted before the source's random
        // Dragon attack is selected, leaving no live target for sub_21AB0.
        // Subsequent damage, death and the child's expiry stay source-owned.
        let live = &mut campaign.simulation_mut().session.state.live;
        let player_row = &mut live.arena.entities[usize::from(player)];
        player_row.set_max_life(200_000);
        player_row.set_life(200_000);
        let player_row = player_row.clone();
        live.player_life = player_row.life;
        live.shared_spells
            .sync_player_entity_from_authority(&player_row);
    }
    #[derive(Debug)]
    struct ObservedChild {
        handle: SourceEntityHandle,
        parts: Vec<SourceEntityHandle>,
        followed: bool,
        expired: bool,
        no_target_after_death: bool,
        expiry_effect: Option<SourceEntityHandle>,
        countdown_tail: Option<i16>,
        last_state: Option<(usize, u8, i16, u8, i32, bool, u16, i32)>,
    }
    BOSS_DRAGON_RECEIPTS.with(|receipts| *receipts.borrow_mut() = Some(Vec::new()));
    let mut children: Vec<ObservedChild> = Vec::new();
    let mut saw_player_death = false;
    let mut requested_surrender = false;
    let mut previous_player_life = campaign.simulation().shared_spells().player_entity().life;
    let mut boss_states = std::collections::BTreeMap::new();
    let mut last_boss = None;
    let mut waiting_for_visibility = 0_u16;
    let mut saw_boss_visibility = false;
    let mut previous_frame: Option<crate::day_indexed_frame::DayIndexedFrame> = None;
    let mut checked_stale_tick = false;
    for turn in 0..4096 {
        if children.is_empty() {
            // Keep the declared entry pose until the boss naturally
            // selects a Dragon. Source pressure still acts within each
            // turn; after birth the player is left to normal combat.
            campaign
                .simulation_mut()
                .set_entity_position(player, approach)
                .unwrap();
        }
        if !requested_surrender && children.iter().any(|child| child.followed) {
            // Use the real source surrender action after a naturally
            // selected child has entered follow. This establishes the
            // targetless-player branch without changing that child.
            campaign.simulation_mut().apply_source_surrender_input();
            assert!(
                campaign.simulation().shared_spells().player_entity().life < 0,
                "the source surrender input must be admitted while the child follows"
            );
            requested_surrender = true;
        }
        campaign.step(crate::PlayerCommand::default(), 0);
        assert!(
            !campaign
                .simulation()
                .dispatch_events()
                .iter()
                .any(|event| matches!(event, crate::native_world::Mc2DispatchEvent::Error { .. })),
            "Level25 boss source turn {turn}: {:?}",
            campaign.simulation().dispatch_events()
        );
        let generation = campaign.generation();
        if let Some(ref old_frame) = previous_frame
            && !checked_stale_tick
            && old_frame.tick != campaign.tick()
        {
            let before = campaign.state_hash();
            assert!(
                old_frame
                    .apply_primary_visibility(campaign.simulation_mut(), generation)
                    .is_err(),
                "an actual previous-tick frame cannot acknowledge the current arena"
            );
            assert_eq!(campaign.state_hash(), before);
            checked_stale_tick = true;
        }
        let frame = crate::day_indexed_frame::render_level2_day_indexed_frame(
            campaign.inspection(),
            campaign.simulation(),
            &assets,
            generation,
        )
        .unwrap_or_else(|error| panic!("Level25 real source render turn {turn}: {error}"));
        assert!(
            frame.source_sprites_composited,
            "the real owner TMAP bank must render source sprites"
        );
        if turn == 0 {
            let before = campaign.state_hash();
            assert!(
                frame
                    .apply_primary_visibility(campaign.simulation_mut(), generation.wrapping_add(1))
                    .is_err(),
                "a wrong session generation cannot acknowledge this frame"
            );
            assert_eq!(campaign.state_hash(), before);
        }
        let observed = frame
            .apply_primary_visibility(campaign.simulation_mut(), generation)
            .unwrap_or_else(|error| panic!("Level25 primary draw feedback turn {turn}: {error}"));
        saw_boss_visibility |= observed
            .iter()
            .any(|&(slot, slot_generation)| slot == boss && slot_generation == parent.generation);
        previous_frame = Some(frame);
        let simulation = campaign.simulation();
        let arena = simulation.source_arena();
        let boss_row = &simulation.entities()[usize::from(boss)];
        let player_row = &simulation.entities()[usize::from(player)];
        let player_life = simulation.shared_spells().player_entity().life;
        if previous_player_life >= 0 && player_life < 0 {
            saw_player_death = true;
        }
        previous_player_life = player_life;
        let boss_actor = crate::native_world::creatures::creature_10::mc2::load(boss_row);
        if let Some(actor) = boss_actor {
            *boss_states
                .entry((actor.phase, actor.subspell_index))
                .or_insert(0_u32) += 1;
            let distance =
                crate::legacy_sqrt(crate::native_world::wrapping_source_distance_3d(
                    actor.position,
                    player_row.position,
                ));
            last_boss = Some((
                turn,
                actor.phase,
                actor.subspell_index,
                actor.timer,
                actor.summon_mode,
                actor.attack_remaining,
                actor.rng,
                actor.life,
                actor.position,
                player_row.position,
                player_row.life,
                distance,
            ));
            if actor.phase == 1
                && actor.subspell_index & 0x10 != 0
                && actor.subspell_index & 0x40 == 0
                && actor.timer == 0
            {
                waiting_for_visibility = waiting_for_visibility.saturating_add(1);
            } else {
                waiting_for_visibility = 0;
            }
            assert!(
                waiting_for_visibility < 128,
                "boss remains in source approach visibility wait for 128 turns: boss={last_boss:?} states={boss_states:?}"
            );
        }
        let receipts = BOSS_DRAGON_RECEIPTS
            .with(|receipts| std::mem::take(receipts.borrow_mut().as_mut().unwrap()));
        for receipt in receipts {
            match receipt {
                BossDragonReceipt::Born {
                    child,
                    parent: producer,
                    stage,
                    parts,
                } if producer == parent => {
                    assert_eq!(
                        stage, 17,
                        "the real boss constructor launches in source mode17"
                    );
                    children.push(ObservedChild {
                        handle: child,
                        parts,
                        followed: false,
                        expired: false,
                        no_target_after_death: false,
                        expiry_effect: None,
                        countdown_tail: None,
                        last_state: None,
                    });
                }
                BossDragonReceipt::Follow(handle) => {
                    if let Some(child) = children.iter_mut().find(|child| child.handle == handle) {
                        child.followed = true;
                    }
                }
                BossDragonReceipt::NoTarget {
                    child: handle,
                    class3,
                    before,
                    after,
                    living,
                } => {
                    assert_eq!(
                        after,
                        before.wrapping_sub(4),
                        "source no-target mode16 decrements by four"
                    );
                    if living
                        && saw_player_death
                        && !class3.contains(&player)
                        && let Some(child) =
                            children.iter_mut().find(|child| child.handle == handle)
                    {
                        if let Some(previous) = child.countdown_tail {
                            assert_eq!(
                                before, previous,
                                "same child generation must retain its actual countdown between targetless visits"
                            );
                        }
                        child.countdown_tail = Some(after);
                        child.no_target_after_death = true;
                    }
                }
                BossDragonReceipt::Expired {
                    child: handle,
                    effect,
                    hidden,
                    parent_live,
                    countdown,
                } => {
                    if let Some(child) = children.iter_mut().find(|child| child.handle == handle) {
                        assert!(hidden, "actual expiry callback must hide its current root");
                        child.expired = parent_live
                            && countdown <= 0
                            && child.countdown_tail == Some(countdown);
                        child.expiry_effect = effect;
                    }
                }
                _ => {}
            }
        }
        for child in &mut children {
            if arena.resolve(child.handle).is_none() {
                if child.parts.len() == DRAGON_PART_COUNT
                    && child.followed
                    && child.expired
                    && child.no_target_after_death
                    && child.expiry_effect.is_some()
                    && child
                        .parts
                        .iter()
                        .all(|part| arena.resolve(*part).is_none())
                {
                    assert!(
                        saw_boss_visibility && checked_stale_tick,
                        "actual boss visibility and stale-frame rejection must be observed"
                    );
                    eprintln!(
                        "boss Dragon natural expiry: turn={turn} child={:?} body={:?} last={:?}",
                        child.handle, child.parts, child.last_state
                    );
                    BOSS_DRAGON_RECEIPTS.with(|receipts| *receipts.borrow_mut() = None);
                    return;
                }
            } else {
                let root = arena
                    .objects
                    .authored_class5()
                    .iter()
                    .find(|row| row.source_entity_index == child.handle.source_slot)
                    .unwrap();
                let state = arena
                    .objects
                    .authored_dragons()
                    .iter()
                    .find(|row| row.source_entity_index == child.handle.source_slot)
                    .unwrap();
                child.last_state = Some((
                    turn,
                    state.stage_var2,
                    state.stage_remaining,
                    root.action,
                    root.life,
                    root.drawing_enabled,
                    root.word_0x96_150,
                    simulation.shared_spells().player_entity().life,
                ));
            }
        }
        if saw_player_death && !children.is_empty() {
            let remaining_candidate = children.iter().any(|child| {
                child.expired && child.expiry_effect.is_some() && child.no_target_after_death
                    || arena.resolve(child.handle).is_some()
                        && arena.objects.authored_class5().iter().any(|row| {
                            row.source_entity_index == child.handle.source_slot && row.life >= 0
                        })
            });
            assert!(
                remaining_candidate,
                "actual combat left no living pre-death summon to exercise no-target expiry: turn={turn} children={children:?} boss={last_boss:?}"
            );
        }
    }
    panic!(
        "natural boss Dragon did not complete launch/follow/expiry: boss={boss} children={children:?} visibility={saw_boss_visibility} boss_state={last_boss:?} states={boss_states:?}"
    );
}

#[test]
fn dragon_part_reads_current_typed_death_burst_and_only_needed_orientation() {
    // Configured predecessor relations use actual constructors and the
    // real part adapter; they do not claim ordinary allocator pressure.
    let session = crate::native_world::tests::level_two_campaign_session();
    let particles = &session.session.definition.presentation.particles;
    let mut arena = session.source_arena().clone();
    let mut terrain = session.canonical_terrain().clone();
    let position = session.state.position;
    let root = arena
        .objects
        .allocate_authored_dragon(601, position, DRAGON_LIFE, &terrain)
        .expect("actual Dragon constructor creates its parts");
    let parts = arena
        .objects
        .authored_dragon_parts()
        .iter()
        .filter(|part| part.entity_id == root.source_entity_index)
        .map(|part| part.source_entity_index)
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), DRAGON_PART_COUNT);

    let burst_position = Position {
        x: position.x.wrapping_add(512),
        y: position.y.wrapping_add(768),
        ..position
    };
    let burst = arena
        .objects
        .spawn_death_burst_from_death_with_id(
            root.source_entity_index,
            root.source_entity_index,
            burst_position,
        )
        .expect("actual 10/1 death-burst constructor");
    arena.entities[usize::from(burst)].set_yaw(913);
    let view = source_target::read(&arena, Default::default(), burst)
        .unwrap()
        .unwrap();
    assert_eq!(
        (view.class, view.model, view.position, view.yaw),
        (10, 1, burst_position, Some(0)),
        "typed NewEvent orientation must not inherit its stale raw shadow"
    );
    let prior_scratch = Position {
        x: 1234,
        y: 5678,
        z: 90,
    };
    terrain.set_source_predicted_position(prior_scratch);
    {
        let part = arena
            .objects
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.source_entity_index == parts[0])
            .unwrap();
        part.previous_entity_index = burst;
        part.source_byte_39 = 0;
        part.source_byte_3e = 0;
    }
    assert!(
        step_part_in_arena(
            &mut arena,
            &mut terrain,
            particles,
            parts[0],
            Default::default()
        )
        .unwrap()
    );
    let part = arena
        .objects
        .authored_dragon_parts()
        .iter()
        .find(|part| part.source_entity_index == parts[0])
        .unwrap();
    assert!(!part.drawing_enabled && part.active);
    assert_eq!(
        (part.position, part.yaw),
        (burst_position, 0),
        "the stationary source branch copies current predecessor pose after hiding"
    );
    assert_eq!(
        terrain.source_predicted_position(),
        prior_scratch,
        "the stationary branch does not write source movement scratch"
    );

    let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
        &mut arena,
        &mut terrain,
        root.source_entity_index,
        burst_position,
    )
    .unwrap()
    .expect("actual typed player-death marker")
    .source_entity_index;
    assert_eq!(
        source_target::read(&arena, Default::default(), marker)
            .unwrap()
            .unwrap()
            .yaw,
        None
    );
    let (from, distance) = {
        let part = arena
            .objects
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.source_entity_index == parts[1])
            .unwrap();
        part.previous_entity_index = marker;
        part.source_byte_39 = 1;
        part.source_byte_3e = 0;
        (part.position, part.word_0x36)
    };
    let (yaw, pitch) = crate::combat::projectile::projectile_guidance_angles(from, burst_position);
    let mut expected = burst_position;
    crate::move_entity(&mut expected, yaw, pitch, distance.wrapping_neg());
    assert!(
        step_part_in_arena(
            &mut arena,
            &mut terrain,
            particles,
            parts[1],
            Default::default()
        )
        .unwrap()
    );
    let part = arena
        .objects
        .authored_dragon_parts()
        .iter()
        .find(|part| part.source_entity_index == parts[1])
        .unwrap();
    assert!(!part.drawing_enabled && part.active);
    assert_eq!(
        (part.position, part.yaw, part.pitch),
        (expected, yaw, pitch),
        "the moving source branch never reads predecessor yaw"
    );
    assert_eq!(
        terrain.source_predicted_position(),
        expected,
        "the actual moving Dragon part publishes its source proposal"
    );
}

#[test]
fn dragon_separation_uses_source_ids_and_each_callback_axis_rules() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let terrain = &session.session.state.live.terrain;
    let mut economy = session.source_arena().objects.clone();
    let mut first = economy
        .allocate_authored_dragon(575, session.state.position, DRAGON_LIFE, terrain)
        .unwrap();
    let mut second = economy
        .allocate_authored_dragon(576, session.state.position, DRAGON_LIFE, terrain)
        .unwrap();
    first.position.x = 100;
    second.position.x = 110;
    let ids = [first.source_entity_index, second.source_entity_index];
    let mut states = economy.authored_dragons.clone();
    let first_id = states
        .iter()
        .find(|row| row.source_entity_index == ids[0])
        .unwrap()
        .entity_id;
    states
        .iter_mut()
        .find(|row| row.source_entity_index == ids[1])
        .unwrap()
        .entity_id = first_id;
    assert!(
        first_close_dragon(first, &ids, &[first, second], &states, 171, false).is_none(),
        "summons carrying one source id do not repel each other"
    );
    states
        .iter_mut()
        .find(|row| row.source_entity_index == ids[1])
        .unwrap()
        .entity_id = ids[1];
    assert_eq!(
        first_close_dragon(first, &ids, &[first, second], &states, 171, false)
            .unwrap()
            .source_entity_index,
        ids[1]
    );
    first.position.x = 0;
    second.position.x = u16::MAX;
    assert!(!dragon_axes_within(first.position, second.position, 171));
    assert!(dragon_signed_axes_within(
        first.position,
        second.position,
        256
    ));
    first.position.x = 32767;
    second.position.x = 32768;
    assert!(dragon_axes_within(first.position, second.position, 171));
    assert!(!dragon_signed_axes_within(
        first.position,
        second.position,
        256
    ));
}

#[test]
fn dragon_default_properties_and_source_assets_reach_the_constructor() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let terrain = &session.session.state.live.terrain;
    let mut economy = session.source_arena().objects.clone();
    let root = economy
        .allocate_authored_dragon(
            575,
            session.state.position,
            DRAGON_CLASS_PROPERTIES.max_life,
            terrain,
        )
        .expect("source-default Dragon constructor");
    let properties = DRAGON_CLASS_PROPERTIES;
    assert_eq!(
        (root.max_life, root.life, root.max_mana),
        (4_000, 4_000, 4_500)
    );
    assert_eq!(
        (root.minimum_speed, root.maximum_speed, root.actual_speed),
        (
            properties.minimum_speed,
            properties.maximum_speed,
            properties.initial_speed
        )
    );
    assert_eq!(
        (root.subspell_index, root.particle_index),
        (properties.contact_damage, MC2_DRAGON_ASSETS.root_particle)
    );
    let runtime = economy
        .authored_class5_runtime
        .iter()
        .find(|row| row.source_entity_index == root.source_entity_index)
        .unwrap();
    assert_eq!(runtime.descriptor_index, MC2_DRAGON_ASSETS.descriptor);
    let parts = economy
        .authored_dragon_parts
        .iter()
        .filter(|part| part.active && part.entity_id == root.source_entity_index)
        .collect::<Vec<_>>();
    assert_eq!(parts.len(), DRAGON_PART_COUNT);
    for (index, part) in parts.iter().enumerate() {
        assert_eq!(
            part.particle_index,
            MC2_DRAGON_ASSETS.first_part_particle + index as u16
        );
        assert_eq!(part.word_0x36, properties.part_spacing[index] / 2);
        assert_eq!(
            (part.render_yaw, part.render_fov),
            (
                properties.part_height[index] / 2,
                properties.part_height[index] / 2
            )
        );
        assert_eq!(
            part.mana,
            if index == 0 {
                properties.initial_mana
            } else {
                properties.max_mana >> 5
            }
        );
    }
    assert_eq!(MC2_DRAGON_ASSETS.attack_sound, 8);
}

#[test]
fn dragon_constructor_respects_source_free_stack_and_partial_chain() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let terrain = &session.session.state.live.terrain;
    let mut economy = session.source_arena().objects.clone();
    while economy.free_slot_count() > 17 {
        economy
            .allocate_slot()
            .expect("consume an ordinary free slot");
    }
    let mut replaceable = Vec::new();
    economy.for_each_live_replaceable_arena_row(|slot, _| replaceable.push(slot));
    economy.replacement_cursor_exclusions.extend(replaceable);

    let mut refused = economy.clone();
    refused.allocate_slot().unwrap();
    refused.allocate_slot().unwrap();
    let before = refused.reset_hash();
    assert!(
        refused
            .allocate_authored_dragon(575, session.state.position, DRAGON_LIFE, terrain)
            .is_none()
    );
    assert_eq!(refused.free_slot_count(), 15);
    assert_eq!(
        refused.reset_hash(),
        before,
        "admission must precede NewEvent"
    );

    let mut partial = economy.clone();
    partial.allocate_slot().unwrap();
    let root = partial
        .allocate_authored_dragon(575, session.state.position, DRAGON_LIFE, terrain)
        .expect("sixteen free slots admit a partial chain");
    let body: Vec<_> = partial
        .authored_dragon_parts
        .iter()
        .filter(|row| row.active && row.entity_id == root.source_entity_index)
        .collect();
    assert_eq!(body.len(), 15);
    assert_eq!(partial.free_slot_count(), 0);
    assert_eq!(root.mana, DRAGON_SEGMENT_MANA);
    assert_eq!(body[0].mana, DRAGON_INITIAL_MANA);
    assert!(
        body[1..]
            .iter()
            .all(|part| part.mana == DRAGON_SEGMENT_MANA)
    );
    let runtime = partial
        .authored_class5_runtime
        .iter()
        .find(|row| row.source_entity_index == root.source_entity_index)
        .unwrap();
    let mut previous = root.source_entity_index;
    let mut next = runtime.linked_head;
    for part in body {
        assert_eq!(
            (part.source_entity_index, part.previous_entity_index),
            (next, previous)
        );
        previous = part.source_entity_index;
        next = part.next_entity_index;
    }
    assert_eq!(next, 0);

    let root = economy
        .allocate_authored_dragon(575, session.state.position, DRAGON_LIFE, terrain)
        .expect("seventeen free slots admit the full chain");
    assert_eq!(
        economy
            .authored_dragon_parts
            .iter()
            .filter(|row| row.active && row.entity_id == root.source_entity_index)
            .count(),
        16
    );
    assert_eq!(economy.free_slot_count(), 0);
}

#[test]
fn alliance_impact_controls_dragon_attack_and_returns_original_actor() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let mut runtime = session.session.state.live.core.runtime.clone();
    let owner = session.state.entity_index;
    let position = session.state.position;
    let dragon = arena
        .objects
        .allocate_authored_dragon(575, position, DRAGON_LIFE, &terrain)
        .expect("real Dragon constructor");
    let slot = dragon.source_entity_index;
    arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap()
        .source_byte_3e = 0;
    bind_authored_stage_in_arena(&mut arena, &mut runtime, slot, 6).unwrap();
    assert_eq!(
        arena
            .objects
            .authored_dragons
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .stage_var2,
        2
    );
    let target = arena
        .allocate_source_slot_with_terrain(&mut terrain)
        .expect("target slot");
    let mut target_row = crate::world::terrain::cave_features::new_event(target, 1, position);
    target_row.class = 3;
    target_row.model = 0;
    target_row.record[67] = 3;
    target_row.set_life(1_000);
    arena.entities[usize::from(target)] = target_row;
    arena.entities[usize::from(owner)].set_life(1_000);
    arena.entities[usize::from(owner)].set_source_word_96(target);
    let effect = crate::native_world::alliance_spell::construct_impact(&mut arena, &mut terrain)
        .expect("Alliance terminal");
    let effect_row = &mut arena.entities[usize::from(effect)];
    effect_row.source_id = owner;
    effect_row.record[30..32].copy_from_slice(&owner.to_le_bytes());
    effect_row.set_source_word_96(slot);
    effect_row.set_subspell_index(3);
    effect_row.record[74] = 16;
    let impact =
        crate::native_world::alliance_spell::step_impact(&mut arena, effect, &[slot]).unwrap();
    assert_eq!(impact.affected_entities, vec![slot]);
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (state.stage_var2, state.parent_entity_index, state.entity_id),
        (14, owner, slot)
    );
    assert_eq!((state.stage_remaining, state.alliance_duration), (3, 3));
    assert!(arena.entities[usize::from(effect)].drawing_disabled());
    let step = step_alliance_stage_slot(
        &mut arena,
        slot,
        &[slot],
        &[],
        &mut terrain,
        Default::default(),
    )
    .unwrap();
    assert!(step.retained_for_epilogue);
    assert_eq!(step.spell_feedback, vec![(owner, 24)]);
    let source = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (source.action, source.word_0x96_150),
        (DRAGON_ATTACK_ACTION, target)
    );
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(state.stage_remaining, 2);
    assert_eq!(state.control_flags & 0x0600_0000, 0x0400_0000);
    assert!(
        arena
            .objects
            .authored_dragon_parts
            .iter()
            .filter(|part| part.active && part.entity_id == slot)
            .all(|part| part.control_flags & 0x0600_0000 == 0x0400_0000)
    );
    let attack =
        step_attack_in_arena(&mut arena, &mut terrain, slot, &[slot], Default::default()).unwrap();
    assert!(
        attack.fireball.is_some(),
        "the converted Dragon reaches its real attack producer"
    );
    assert_eq!(
        arena
            .objects
            .authored_dragons
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .stage_remaining,
        1
    );
    let denied =
        step_attack_in_arena(&mut arena, &mut terrain, slot, &[slot], Default::default()).unwrap();
    assert!(denied.fireball.is_none());
    prepare_boss_stage_pass(&mut arena, &[slot]);
    step_alliance_stage_slot(
        &mut arena,
        slot,
        &[slot],
        &[],
        &mut terrain,
        Default::default(),
    )
    .unwrap();
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(
        (state.stage_var2, state.parent_entity_index, state.entity_id),
        (10, 0, slot)
    );
    assert_eq!(
        state.stage_var1, 6,
        "Alliance restores the source StageVar index"
    );
    assert_eq!(state.control_flags & 0x0600_0000, 0);
    assert!(
        arena
            .objects
            .authored_dragon_parts
            .iter()
            .filter(|part| part.active && part.entity_id == slot)
            .all(|part| part.control_flags & 0x0600_0000 == 0)
    );
    prepare_alliance_stage_pass(&mut arena, &mut runtime, &[slot], Default::default()).unwrap();
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!((state.stage_var1, state.stage_var2), (6, 2));
    let resumed = step_authored_stage_in_arena(
        &mut arena,
        &runtime,
        &mut terrain,
        slot,
        &[],
        &[slot],
        &[],
        Default::default(),
    )
    .unwrap();
    assert!(
        resumed.retained_for_epilogue,
        "restored source guard executes on the original Dragon"
    );

    // The same owner-level runtime supplies patrol kind1 and wander kind6.
    // Reapply the actual terminal and expire each binding before visiting
    // its restored callback, rather than only testing the route helper.
    for (stage_index, mode) in [(1, 1), (2, 6)] {
        bind_authored_stage_in_arena(&mut arena, &mut runtime, slot, stage_index).unwrap();
        let state = arena
            .objects
            .authored_dragons
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!((state.stage_var1, state.stage_var2), (stage_index, mode));
        let effect =
            crate::native_world::alliance_spell::construct_impact(&mut arena, &mut terrain)
                .unwrap();
        let row = &mut arena.entities[usize::from(effect)];
        row.source_id = owner;
        row.record[30..32].copy_from_slice(&owner.to_le_bytes());
        row.set_source_word_96(slot);
        row.set_subspell_index(1);
        row.record[74] = 16;
        let impact =
            crate::native_world::alliance_spell::step_impact(&mut arena, effect, &[slot]).unwrap();
        assert_eq!(impact.affected_entities, vec![slot]);
        step_alliance_stage_slot(
            &mut arena,
            slot,
            &[slot],
            &[],
            &mut terrain,
            Default::default(),
        )
        .unwrap();
        let state = arena
            .objects
            .authored_dragons
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!((state.stage_var1, state.stage_var2), (stage_index, 10));
        prepare_alliance_stage_pass(&mut arena, &mut runtime, &[slot], Default::default()).unwrap();
        let state = arena
            .objects
            .authored_dragons
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!((state.stage_var1, state.stage_var2), (stage_index, mode));
        let resumed = step_authored_stage_in_arena(
            &mut arena,
            &runtime,
            &mut terrain,
            slot,
            &[],
            &[slot],
            &[],
            Default::default(),
        )
        .unwrap();
        assert!(
            resumed.retained_for_epilogue,
            "restored Dragon stage {mode} executes"
        );
    }
}

#[test]
fn boss_dragon_constructor_preserves_live_tail_when_root_slot_is_reused() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let parent_slot = session.state.entity_index;
    let parent = arena.handle(parent_slot).unwrap();
    let old = allocate_boss_summoned(
        &mut arena,
        &mut terrain,
        session.state.position,
        parent,
        parent_slot,
        parent_slot,
        0,
    )
    .unwrap()
    .unwrap();
    let tail = *arena
        .objects
        .authored_dragon_parts
        .iter()
        .find(|part| part.active && part.entity_id == old.source_slot)
        .unwrap();
    let tail_handle = arena.handle(tail.source_entity_index).unwrap();
    let empty = std::collections::BTreeMap::new();
    let identity = arena
        .creature_runtime_identity(tail.source_entity_index, &empty, &empty)
        .expect("summoned tail has its own generation-bound origin");
    assert_eq!(identity.handle, tail_handle);
    assert_eq!(identity.kind, crate::level_definition::CreatureKind::Dragon);
    assert_eq!(identity.root_slot, old.source_slot);
    assert_eq!(
        identity.role,
        crate::campaign::source_arena::CreatureRuntimeRole::MultipartPart
    );
    assert_eq!(
        identity.origin,
        CreatureRootOrigin::CreatureConversion {
            producer_slot: parent_slot
        }
    );
    let hash = arena.reset_hash_with_terrain(&terrain);
    assert_eq!(arena.clone().reset_hash_with_terrain(&terrain), hash);
    let tile = ((tail.position.x >> 8) as u8, (tail.position.y >> 8) as u8);
    assert!(
        arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&tail.source_entity_index)
    );

    // Explicit retirement prerequisite; the real encounter gate supplies
    // its own unforced expiry and remains the end-to-end acceptance.
    arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == old.source_slot)
        .unwrap()
        .drawing_enabled = false;
    prepare_retiring_dragon_rows(&mut arena, &mut terrain).unwrap();
    retire_hidden_boss_dragons_at_source_boundary(&mut arena);
    arena.objects.reclaim_inactive_slots_at_source_boundary();
    arena.prune_dynamic_dragon_part_origins();
    assert!(arena.resolve(old).is_none());
    assert_eq!(
        arena.creature_runtime_identity(tail.source_entity_index, &empty, &empty),
        Some(identity)
    );

    let mut new_position = session.state.position;
    new_position.x = new_position.x.wrapping_add(4096);
    let fresh = allocate_boss_summoned(
        &mut arena,
        &mut terrain,
        new_position,
        parent,
        parent_slot,
        parent_slot,
        0,
    )
    .unwrap()
    .unwrap();
    assert_eq!(fresh.source_slot, old.source_slot);
    assert_ne!(fresh.generation, old.generation);
    assert_eq!(arena.handle(tail.source_entity_index), Some(tail_handle));
    assert_eq!(
        arena.creature_runtime_identity(tail.source_entity_index, &empty, &empty),
        Some(identity)
    );
    let retained = arena
        .objects
        .authored_dragon_parts
        .iter()
        .find(|part| part.source_entity_index == tail.source_entity_index)
        .unwrap();
    assert_eq!(retained.position, tail.position);
    assert_eq!(retained.previous_entity_index, tail.previous_entity_index);
    assert_eq!(retained.next_entity_index, tail.next_entity_index);
    assert!(
        arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&tail.source_entity_index)
    );
    let head = arena
        .objects
        .authored_class5_runtime
        .iter()
        .find(|row| row.source_entity_index == fresh.source_slot)
        .unwrap()
        .linked_head;
    assert_ne!(head, tail.source_entity_index);
    assert_eq!(
        arena
            .objects
            .authored_dragon_parts
            .iter()
            .find(|part| part.source_entity_index == head)
            .unwrap()
            .position,
        new_position
    );

    arena
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == tail.source_entity_index)
        .unwrap()
        .drawing_enabled = false;
    prepare_retiring_dragon_rows(&mut arena, &mut terrain).unwrap();
    retire_hidden_boss_dragons_at_source_boundary(&mut arena);
    arena.objects.reclaim_inactive_slots_at_source_boundary();
    arena.prune_dynamic_dragon_part_origins();
    assert!(arena.resolve(tail_handle).is_none());
    assert_eq!(arena.allocate_source_slot(), Some(tail.source_entity_index));
    assert_ne!(
        arena.slot_generation(tail.source_entity_index),
        tail_handle.generation
    );
    assert!(
        arena
            .creature_runtime_identity(tail.source_entity_index, &empty, &empty)
            .is_none()
    );
}

#[test]
fn boss_dragon_constructor_launch_parent_loss_and_reclaim_use_real_parts() {
    let session = crate::native_world::tests::level_two_campaign_session();
    let mut arena = session.source_arena().clone();
    let mut terrain = session.session.state.live.terrain.clone();
    let particles = &session.session.definition.presentation.particles;
    let parent_slot = session.state.entity_index;
    let parent = arena.handle(parent_slot).expect("live source parent");
    let handle = allocate_boss_summoned(
        &mut arena,
        &mut terrain,
        session.state.position,
        parent,
        parent_slot,
        parent_slot,
        0,
    )
    .unwrap()
    .expect("real Dragon has capacity");
    let slot = handle.source_slot;
    assert_eq!(arena.creature_parent_binding(handle), Some(parent));
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(state.entity_id, parent_slot);
    assert_eq!(arena.objects.source_owner(slot), 0);
    let current = crate::native_world::source_target::read(
        &arena,
        crate::native_world::source_target::Context::default(),
        slot,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        current.source_id, parent_slot,
        "boss root keeps the boss ID"
    );
    let mut other_id = arena.clone();
    other_id
        .objects
        .authored_dragons
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap()
        .entity_id ^= 1;
    assert_ne!(
        arena.reset_hash_with_terrain(&terrain),
        other_id.reset_hash_with_terrain(&terrain)
    );
    assert_eq!(
        arena
            .objects
            .authored_dragon_parts
            .iter()
            .filter(|part| part.active && part.entity_id == slot)
            .count(),
        DRAGON_PART_COUNT
    );
    let part_slot = arena
        .objects
        .authored_dragon_parts
        .iter()
        .find(|part| part.active && part.entity_id == slot)
        .unwrap()
        .source_entity_index;
    // The typed body is a non-player target. A stale raw shadow must not
    // override its current life/position, and hiding the same body rejects it.
    let mut target_arena = arena.clone();
    target_arena.entities[usize::from(part_slot)].set_life(-1);
    let target = current_attack_target(&target_arena, Default::default(), part_slot)
        .unwrap()
        .unwrap();
    assert_eq!(
        target.position,
        target_arena
            .objects
            .authored_dragon_parts
            .iter()
            .find(|part| part.source_entity_index == part_slot)
            .unwrap()
            .position
    );
    let mut hidden_target = target_arena.clone();
    let hidden_part = hidden_target
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == part_slot)
        .unwrap();
    hidden_part.drawing_enabled = false;
    hidden_part.control_flags |= 0x400;
    assert!(
        current_attack_target(&hidden_target, Default::default(), part_slot)
            .unwrap()
            .is_none()
    );
    for hidden in [false, true] {
        let mut attack = if hidden {
            hidden_target.clone()
        } else {
            target_arena.clone()
        };
        let mut attack_world = terrain.clone();
        let source = attack
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        source.action = DRAGON_ATTACK_ACTION;
        source.source_byte_3e = 0;
        source.word_0x96_150 = part_slot;
        let step = step_attack_in_arena(
            &mut attack,
            &mut attack_world,
            slot,
            &[],
            Default::default(),
        )
        .unwrap();
        let source = attack
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(step.fireball.is_some(), !hidden);
        assert_eq!(
            source.action,
            if hidden {
                DRAGON_ROAM_ACTION
            } else {
                DRAGON_ATTACK_ACTION
            }
        );
        if let Some(launch) = step.fireball {
            assert_eq!(launch.target_entity_index, part_slot);
        }
    }
    let mut self_target = arena.clone();
    let mut self_world = terrain.clone();
    let source = self_target
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    source.action = DRAGON_ATTACK_ACTION;
    source.source_byte_3e = 0;
    source.word_0x96_150 = slot;
    let before = source.position;
    let step = step_attack_in_arena(
        &mut self_target,
        &mut self_world,
        slot,
        &[],
        Default::default(),
    )
    .unwrap();
    let moved = self_target
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap()
        .position;
    assert_ne!(moved, before, "source motion must precede the target read");
    assert_eq!(step.fireball.unwrap().target_position, moved);
    for (is_part, suppressed) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut dying = arena.clone();
        let mut world = terrain.clone();
        let death_slot = if is_part { part_slot } else { slot };
        let old_handle = dying.handle(death_slot).unwrap();
        let events_before = dying.objects.events().len();
        let (position, expected_mana) = if is_part {
            let part = dying
                .objects
                .authored_dragon_parts
                .iter_mut()
                .find(|part| part.source_entity_index == death_slot)
                .unwrap();
            part.action = DRAGON_KILL_ACTION;
            part.source_byte_3e = 0;
            if suppressed {
                part.control_flags |= 0x10_0000;
            }
            (part.position, part.mana)
        } else {
            let root = dying
                .objects
                .authored_class5
                .iter_mut()
                .find(|root| root.source_entity_index == death_slot)
                .unwrap();
            root.action = DRAGON_KILL_ACTION;
            root.source_byte_3e = 0;
            let position = root.position;
            let mana = root.mana;
            if suppressed {
                dying
                    .objects
                    .authored_dragons
                    .iter_mut()
                    .find(|state| state.source_entity_index == death_slot)
                    .unwrap()
                    .control_flags |= 0x10_0000;
            }
            (position, mana)
        };
        if is_part {
            dying
                .objects
                .authored_dragon_parts
                .iter_mut()
                .find(|part| part.source_entity_index == death_slot)
                .unwrap()
                .previous_entity_index = u16::MAX;
            let mut following = dying.clone();
            following
                .objects
                .authored_dragon_parts
                .iter_mut()
                .find(|part| part.source_entity_index == death_slot)
                .unwrap()
                .action = DRAGON_PART_ACTION;
            assert!(
                step_part_in_arena(
                    &mut following,
                    &mut world,
                    particles,
                    death_slot,
                    source_target::Context::default(),
                )
                .is_err(),
                "a live follower still requires its actual predecessor"
            );
            assert!(
                step_part_in_arena(
                    &mut dying,
                    &mut world,
                    particles,
                    death_slot,
                    source_target::Context::default(),
                )
                .unwrap()
            );
            assert!(dying.objects.authored_dragon_parts.iter().any(
                |part| part.source_entity_index == death_slot
                    && part.active
                    && !part.drawing_enabled
            ));
        } else {
            let result =
                step_lifecycle_in_arena(&mut dying, &mut world, particles, death_slot).unwrap();
            assert!(result.handled && result.retained_for_epilogue);
            assert!(
                dying
                    .objects
                    .authored_class5
                    .iter()
                    .any(|root| root.source_entity_index == death_slot
                        && root.active
                        && !root.drawing_enabled)
            );
        }
        assert!(
            dying.resolve(old_handle).is_some(),
            "death stays allocated through the source tail"
        );
        assert!(
            dying
                .objects
                .events()
                .iter()
                .skip(events_before)
                .any(|event| matches!(
                    event, crate::native_world::EconomyEvent::ManaSphereSpawned {
                        source_entity_index, mana, ..
                    } if *source_entity_index == death_slot && *mana == expected_mana
                )),
            "Dragon death converts its real mana at the source address"
        );
        let burst_id = dying.objects.events().iter().find_map(|event| match event {
            crate::native_world::EconomyEvent::DeathBurstSpawned {
                parent_entity_index,
                id_entity_index,
                ..
            } if *parent_entity_index == death_slot => Some(*id_entity_index),
            _ => None,
        });
        if suppressed {
            assert!(burst_id.is_none());
        } else {
            assert_eq!(burst_id, Some(if is_part { slot } else { parent_slot }));
        }
        let tile = ((position.y >> 8) << 8) | (position.x >> 8);
        prepare_retiring_dragon_rows(&mut dying, &mut world).unwrap();
        retire_hidden_boss_dragons_at_source_boundary(&mut dying);
        dying.objects.reclaim_inactive_slots_at_source_boundary();
        assert!(dying.resolve(old_handle).is_none());
        assert!(
            !dying
                .objects
                .map_chains
                .entity_chain(tile as u8, (tile >> 8) as u8)
                .contains(&death_slot)
        );
        assert_eq!(
            world.planes().entity_indices[usize::from(tile)],
            dying.objects.map_chains.tile_head(tile) as i16
        );
    }
    let source = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    source.actual_speed = 24;
    source.source_byte_3e = 1;
    assert!(
        step_boss_stage_slot(
            &mut arena,
            &mut terrain,
            particles,
            slot,
            &[],
            &[],
            &[],
            &[],
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let state = arena
        .objects
        .authored_dragons
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!((state.stage_var2, state.stage_remaining), (16, 250));
    for attacker in [parent_slot, 112] {
        let mut hit = arena.clone();
        let mut world = terrain.clone();
        let root = hit
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        root.word_0x96_150 = 0;
        root.pending_word_0x62 = attacker;
        hit.objects
            .authored_class5_runtime
            .iter_mut()
            .find(|row| row.source_entity_index == slot)
            .unwrap()
            .pending_damage = 1;
        let outcome = step_boss_stage_slot(
            &mut hit,
            &mut world,
            particles,
            slot,
            &[],
            &[],
            &[],
            &[],
            Default::default(),
        )
        .unwrap();
        assert!(outcome.retained_for_epilogue);
        assert_eq!(
            outcome.spell_feedback,
            (attacker != parent_slot).then_some((parent_slot, 19))
        );
        let root = hit
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(root.pending_word_0x62, 0);
        assert_eq!(root.life, DRAGON_LIFE - 1);
        assert_eq!(
            root.action,
            if attacker == parent_slot {
                DRAGON_STAGE_ACTION
            } else {
                DRAGON_ATTACK_ACTION
            }
        );
    }
    for parent_alive in [true, false] {
        let mut typed = arena.clone();
        let mut world = terrain.clone();
        let mut runtime = session.session.state.live.core.runtime.clone();
        let typed_parent = super::super::firefly::allocate_summoned(
            &mut typed,
            &mut runtime,
            &mut world,
            particles,
            session.state.position,
            parent_slot,
            parent_slot,
            parent_slot,
        )
        .unwrap()
        .unwrap();
        let row = typed
            .objects
            .authored_class5
            .iter_mut()
            .find(|row| row.source_entity_index == typed_parent.source_slot)
            .unwrap();
        row.life = if parent_alive { 600 } else { -1 };
        typed.entities[usize::from(typed_parent.source_slot)].set_life(if parent_alive {
            -1
        } else {
            600
        });
        let state = typed
            .objects
            .authored_dragons
            .iter_mut()
            .find(|state| state.source_entity_index == slot)
            .unwrap();
        state.parent_entity_index = typed_parent.source_slot;
        state.parent_generation = typed_parent.generation;
        let outcome = step_boss_stage_slot(
            &mut typed,
            &mut world,
            particles,
            slot,
            &[],
            &[],
            &[],
            &[],
            Default::default(),
        )
        .unwrap();
        assert!(outcome.retained_for_epilogue);
        let root = typed
            .objects
            .authored_class5
            .iter()
            .find(|row| row.source_entity_index == slot)
            .unwrap();
        assert_eq!(root.drawing_enabled, parent_alive);
    }
    let root = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    root.action = DRAGON_ROAM_ACTION;
    prepare_boss_stage_pass(&mut arena, &[slot]);
    let root = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(root.action, DRAGON_STAGE_ACTION);
    root.action = DRAGON_ATTACK_ACTION;
    prepare_boss_stage_pass(&mut arena, &[slot]);
    let root = arena
        .objects
        .authored_class5
        .iter_mut()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert_eq!(root.action, DRAGON_ATTACK_ACTION);
    root.action = DRAGON_STAGE_ACTION;
    arena.entities[usize::from(parent_slot)].disable_drawing();
    assert!(
        step_boss_stage_slot(
            &mut arena,
            &mut terrain,
            particles,
            slot,
            &[],
            &[],
            &[],
            &[],
            Default::default()
        )
        .unwrap()
        .retained_for_epilogue
    );
    let root = arena
        .objects
        .authored_class5
        .iter()
        .find(|row| row.source_entity_index == slot)
        .unwrap();
    assert!(
        root.active && !root.drawing_enabled,
        "root remains for its same-pass tail"
    );
    let tile = ((root.position.x >> 8) as u8, (root.position.y >> 8) as u8);
    assert!(
        arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&slot)
    );
    let final_root_position = root.position;
    let final_root_yaw = root.yaw;
    prepare_retiring_dragon_rows(&mut arena, &mut terrain).unwrap();
    retire_hidden_boss_dragons_at_source_boundary(&mut arena);
    arena
        .rebuild_source_arena_with_terrain(&mut terrain, &[])
        .unwrap();
    assert!(arena.resolve(handle).is_none());
    assert_eq!(
        arena.entities[usize::from(slot)].position,
        final_root_position
    );
    assert_eq!(arena.entities[usize::from(slot)].yaw, final_root_yaw);
    assert!(
        !arena
            .objects
            .map_chains
            .entity_chain(tile.0, tile.1)
            .contains(&slot)
    );
    let mut predecessor_slot = slot;
    let mut parts = Vec::new();
    for _ in 0..DRAGON_PART_COUNT {
        let part = arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.active && part.previous_entity_index == predecessor_slot)
            .expect("boss Dragon has the complete linked part chain");
        let part_slot = part.source_entity_index;
        parts.push(arena.handle(part_slot).unwrap());
        predecessor_slot = part_slot;
    }
    let flags_hash_before = arena.objects.reset_hash();
    arena
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == parts[0].source_slot)
        .unwrap()
        .control_flags ^= 0x0010_0000;
    assert_ne!(
        arena.objects.reset_hash(),
        flags_hash_before,
        "per-part flags affect future-state hash"
    );
    arena
        .objects
        .authored_dragon_parts
        .iter_mut()
        .find(|part| part.source_entity_index == parts[0].source_slot)
        .unwrap()
        .control_flags ^= 0x0010_0000;
    assert_eq!(arena.objects.reset_hash(), flags_hash_before);
    for (index, part_handle) in parts.iter().copied().enumerate() {
        let previous_slot = if index == 0 {
            slot
        } else {
            parts[index - 1].source_slot
        };
        let predecessor = &arena.entities[usize::from(previous_slot)];
        let missing = DragonPredecessor {
            class: predecessor.class,
            position: predecessor.position,
            yaw: Some(predecessor.yaw),
        };
        assert_ne!(missing.class, 5, "preceding generation has been reclaimed");
        let part = arena
            .objects
            .authored_dragon_parts
            .iter_mut()
            .find(|part| part.source_entity_index == part_handle.source_slot)
            .unwrap();
        part.source_byte_39 = 1;
        part.pending_word_0x62 = parent_slot;
        part.pending_damage = 23;
        let old_life = part.life;
        assert!(arena.objects.step_authored_dragon_part_slot(
            part_handle.source_slot,
            &terrain,
            missing
        ));
        let part = arena
            .objects
            .authored_dragon_parts()
            .iter()
            .find(|part| part.source_entity_index == part_handle.source_slot)
            .unwrap();
        assert!(part.active && !part.drawing_enabled);
        assert_ne!(part.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
        assert_ne!(
            crate::native_world::area_damage::read_arena_actor(&arena, part_handle.source_slot)
                .unwrap()
                .control_flags
                & ENTITY_DRAW_DISABLED_BIT,
            0
        );
        assert_eq!(
            (part.life, part.word_0x26, part.pending_word_0x62),
            (old_life - 23, parent_slot, 0)
        );
        let part_position = part.position;
        let part_yaw = part.yaw;
        let part_tile = ((part_position.x >> 8) as u8, (part_position.y >> 8) as u8);
        assert!(
            arena
                .objects
                .map_chains
                .entity_chain(part_tile.0, part_tile.1)
                .contains(&part_handle.source_slot)
        );
        if let Some(next) = parts.get(index + 1) {
            let next_part = arena
                .objects
                .authored_dragon_parts
                .iter_mut()
                .find(|part| part.source_entity_index == next.source_slot)
                .unwrap();
            next_part.source_byte_39 = 0;
            next_part.source_byte_3e = 0;
            let hidden_predecessor = DragonPredecessor {
                class: 5,
                position: part_position,
                yaw: Some(part_yaw),
            };
            assert!(arena.objects.step_authored_dragon_part_slot(
                next.source_slot,
                &terrain,
                hidden_predecessor
            ));
            let next_part = arena
                .objects
                .authored_dragon_parts()
                .iter()
                .find(|part| part.source_entity_index == next.source_slot)
                .unwrap();
            assert!(
                next_part.active && next_part.drawing_enabled,
                "hidden predecessor stays class5 in the same pass"
            );
            assert_eq!(next_part.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);
            assert_eq!(
                (next_part.position, next_part.yaw),
                (part_position, part_yaw)
            );
        }
        prepare_retiring_dragon_rows(&mut arena, &mut terrain).unwrap();
        retire_hidden_boss_dragons_at_source_boundary(&mut arena);
        arena
            .rebuild_source_arena_with_terrain(&mut terrain, &[])
            .unwrap();
        assert!(arena.resolve(part_handle).is_none());
        assert_eq!(
            arena.entities[usize::from(part_handle.source_slot)].position,
            part_position
        );
        assert_eq!(
            arena.entities[usize::from(part_handle.source_slot)].yaw,
            part_yaw
        );
        assert!(
            !arena
                .objects
                .map_chains
                .entity_chain(part_tile.0, part_tile.1)
                .contains(&part_handle.source_slot)
        );
    }
    assert!(
        allocate_boss_summoned(
            &mut arena,
            &mut terrain,
            session.state.position,
            SourceEntityHandle {
                source_slot: parent_slot,
                generation: parent.generation.wrapping_add(1)
            },
            parent_slot,
            parent_slot,
            0
        )
        .is_err()
    );
}

#[test]
fn selected_dragon_tracks_current_projectile_and_clears_hidden_threat() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let live = &mut session.session.state.live;
    let mut source = live
        .arena
        .objects
        .allocate_authored_dragon(575, live.core.state.position, DRAGON_LIFE, &live.terrain)
        .unwrap();
    let mut state = *live
        .arena
        .objects
        .authored_dragons
        .iter()
        .find(|state| state.source_entity_index == source.source_entity_index)
        .unwrap();
    state.font_type_index = 32;
    let slot = if source.source_entity_index & 1 == 0 {
        915
    } else {
        914
    };
    live.arena
        .objects
        .map_chains
        .sync_entity(RenderableMapSeed {
            entity_index: slot,
            active: true,
            x: source.position.x,
            y: source.position.y,
        })
        .unwrap();
    let mut projectile = DragonProjectileThreat {
        source_slot: slot,
        target: source.source_entity_index,
        life: 1,
        flags: 4,
        yaw: 0,
    };
    // Boss summons replace id with their boss owner's id. Source 1F0C0
    // matches the projectile against that id, not the root's arena slot.
    let mut summoned_source = source;
    let mut summoned_state = state;
    summoned_state.entity_id = source.source_entity_index.wrapping_add(1);
    let mut summoned_threat = projectile;
    summoned_threat.target = summoned_state.entity_id;
    step_dragon_font_counter(
        &mut summoned_source,
        &mut summoned_state,
        &live.arena.objects.map_chains,
        &[summoned_threat],
    );
    assert_eq!(
        (summoned_source.byte_0x46_70, summoned_source.word_0x24),
        (1, slot)
    );
    let rng = source.entity_rng;
    let position = source.position;
    step_dragon_font_counter(
        &mut source,
        &mut state,
        &live.arena.objects.map_chains,
        &[projectile],
    );
    assert_eq!(
        (
            state.font_type_index,
            state.dodge_remaining,
            source.byte_0x46_70,
            source.word_0x24
        ),
        (31, 5, 1, slot)
    );
    assert_eq!(source.position, position, "first scan arms the next visit");
    let mut expected = position;
    crate::move_entity(
        &mut expected,
        if slot & 1 != 0 { 512 } else { 1536 },
        0,
        240,
    );
    step_dragon_font_counter(
        &mut source,
        &mut state,
        &live.arena.objects.map_chains,
        &[projectile],
    );
    assert_eq!(
        source.position, expected,
        "dodge side uses projectile-slot parity"
    );
    assert_eq!(
        (
            state.font_type_index,
            state.dodge_remaining,
            source.entity_rng
        ),
        (30, 4, rng)
    );
    projectile.flags |= ENTITY_DRAW_DISABLED_BIT;
    step_dragon_font_counter(
        &mut source,
        &mut state,
        &live.arena.objects.map_chains,
        &[projectile],
    );
    assert_eq!(
        (
            state.font_type_index,
            state.dodge_remaining,
            source.byte_0x46_70,
            source.word_0x24
        ),
        (29, 4, 0, 0)
    );
    assert_eq!(source.position, expected);
}
