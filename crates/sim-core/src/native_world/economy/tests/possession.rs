use super::*;

#[test]
fn possession_death_marker_requires_current_class3_but_always_consumes_the_mailbox() {
    let session = level_two_possession_lifecycle_session();
    for (class, relation, expected) in [
        (Some(3), 0, Some(111)),
        (Some(5), 0, None),
        (None, 0, None),
        (Some(3), 77, None),
    ] {
        let mut arena = session.source_arena().clone();
        let mut terrain = session.session.state.live.terrain.clone();
        let marker = crate::native_world::creatures::player_lifecycle::construct_death_marker(
            &mut arena, &mut terrain, 59, session.state.position,
        ).unwrap().unwrap();
        let economy = &mut arena.objects;
        {
            let row = economy
                .player_death_markers
                .iter_mut()
                .find(|row| row.source_entity_index == marker.source_entity_index)
                .unwrap();
            row.player_entity_index = relation;
            row.pending_possession_owner = 111;
            row.pending_possession_payload = 1;
        }
        assert_eq!(
            economy.step_player_death_marker_possession(
                marker.source_entity_index,
                &session.session.state.live.terrain,
                class,
            ),
            expected
        );
        let row = economy
            .player_death_markers
            .iter()
            .find(|row| row.source_entity_index == marker.source_entity_index)
            .unwrap();
        assert_eq!(row.pending_possession_owner, 0);
        assert_eq!(
            row.pending_possession_payload, 1,
            "36AE0 clears only the owner word"
        );
        assert_eq!(row.trigger_player_entity_index, 59);
        assert_eq!(row.player_entity_index, relation);
        assert!(
            row.active && row.control_flags & ENTITY_DRAW_DISABLED_BIT != 0,
            "hide retains its typed row until the next source boundary"
        );
        assert!(economy.map_chains.is_linked(marker.source_entity_index));
        assert!(
            !economy
                .free_source_slots()
                .contains(&marker.source_entity_index)
        );
    }
}

#[test]
fn level_two_possession_contact_retry_preserves_shifted_life_and_prologue_reclaim() {
    let mut session = crate::native_world::tests::level_two_campaign_session();
    let source_id_entity_index = session.state.entity_index;
    let producer = session.entities().iter()
        .filter(|row| row.active && row.class == 11 && row.source_id == 1)
        .min_by_key(|row| row.index)
        .expect("real imported group-1 switch producer").index;
    session.consume_authored_group(0, producer, 1)
        .expect("canonical group-1 source scan");
    let target = session
        .world_objects()
        .spheres()
        .iter()
        .copied()
        .find(|sphere| {
            sphere.active
                && !sphere.pending_delete
                && u16::try_from(sphere.id).ok() != Some(source_id_entity_index)
                && sphere.player_entity_index != source_id_entity_index
        })
        .expect("fixture has an eligible model-39 possession target");
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == target.source_entity_index)
        .expect("eligible contact target remains mutable")
        .owner_entity_index = source_id_entity_index;
    // `sub_108B0` starts at the rounded map cell while map linking uses
    // the source position's high bytes. Keep this allocation-retry case
    // in class 0; the separate search-order test discriminates the
    // width-derived class-1 backtrack.
    let projectile_position = Position {
        x: target.position.x & 0xff00,
        y: target.position.y & 0xff00,
        z: target.position.z,
    };
    let projectile_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            projectile_position,
            source_id_entity_index,
            116,
            0,
            0,
            -POSSESSION_PROJECTILE_SPEED,
            projectile_position,
        )
        .expect("source arena admits possession flyer");
    {
        let mut economy = session.fixture_world_objects_mut();
        let projectile = economy
            .possession_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("spawned possession flyer");
        projectile.position = projectile_position;
        projectile.actual_speed = 0;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: projectile_slot,
                active: true,
                x: projectile_position.x,
                y: projectile_position.y,
            })
            .expect("flyer source slot links to the live map");
        let projectile = *economy
            .possession_projectiles
            .iter()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("source predicate probe flyer");
        assert_eq!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                &economy.spheres,
                projectile,
            ),
            Some(target.source_entity_index),
            "an already player-owned target remains eligible when its raw id differs"
        );
        economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target.source_entity_index)
            .expect("source predicate target row")
            .player_entity_index = source_id_entity_index;
        let excluded_target = *economy
            .spheres
            .iter()
            .find(|sphere| sphere.source_entity_index == target.source_entity_index)
            .expect("source predicate target row remains live");
        assert!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                std::slice::from_ref(&excluded_target),
                projectile,
            )
            .is_none(),
            "the raw playerEntityIndex relation, not owner equality, excludes the target"
        );
        // sub_108B0 continues to other eligible map-chain occupants;
        // excluding this target does not exclude neighboring spheres.
        assert_ne!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                &economy.spheres,
                projectile,
            ),
            Some(target.source_entity_index)
        );
        economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == target.source_entity_index)
            .expect("source predicate target row")
            .player_entity_index = 0;
    }
    let free_after_flyer = session.world_objects().slots.free_slots.clone();
    let life_before_contact = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .expect("live flyer before failed contact")
        .life;
    session.fixture_world_objects_mut().slots.free_slots.clear();

    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "failed model-12 allocation keeps the collision flyer live"
    );
    let retry = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("failed contact retains flyer for a later source callback");
    assert!(retry.active);
    assert_eq!(
        retry.life, life_before_contact,
        "contact does not decrement life"
    );
    assert_eq!(
        retry.position.z,
        target.position.z.wrapping_add(target.collision_yaw),
        "source contact copies the target's temporary collision-axis Z without mutating it"
    );
    assert_eq!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target.source_entity_index)
            .expect("contact target remains live")
            .position,
        target.position,
        "sub_655A0 restores the model-39 raw position after contact"
    );
    assert!(session.world_objects().possession_effects().is_empty());

    // The next rounded map-cell scan can still admit this or another
    // authored sphere. Freeing arena capacity therefore legitimately
    // completes the contact retry; a snapped position does not establish
    // the no-target lifetime branch for the complete sphere roster.
    let mut next_probe = retry;
    let ground = session
        .canonical_terrain()
        .ground_height(next_probe.position);
    if ground > next_probe.position.z {
        next_probe.position.z = ground;
    }
    if let Some(ceiling) = session
        .canonical_terrain()
        .ceiling_height(next_probe.position)
    {
        let limit = ceiling.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT);
        if limit < next_probe.position.z {
            next_probe.position.z = limit;
        }
    }
    let retry_target = {
        let economy = session.world_objects();
        let slot = first_possession_target_sphere_slot(
            &economy.map_chains,
            &economy.spheres,
            next_probe,
        )
        .expect("the complete source map scan retains an eligible retry contact");
        *economy
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == slot)
            .unwrap()
    };
    let mut contact_retry = session.clone();
    contact_retry.fixture_world_objects_mut().slots.free_slots = free_after_flyer.clone();
    assert!(
        !contact_retry
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "the actual admitted retry retires only after model12 allocation succeeds"
    );
    let completed = contact_retry
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .unwrap();
    assert!(!completed.active);
    assert_eq!(completed.life, life_before_contact);
    let impact = contact_retry
        .world_objects()
        .possession_effects()
        .iter()
        .find(|effect| effect.projectile_entity_index == projectile_slot)
        .copied()
        .unwrap();
    assert_eq!(impact.source_id_entity_index, source_id_entity_index);
    assert_eq!(
        impact.position,
        Position {
            z: retry_target
                .position
                .z
                .wrapping_add(retry_target.collision_yaw),
            ..retry_target.position
        }
    );
    assert!(
        contact_retry
            .world_objects()
            .map_chains()
            .is_linked(projectile_slot)
    );
    assert!(
        !contact_retry
            .world_objects()
            .slots.free_slots
            .contains(&projectile_slot)
    );

    // Establish a genuine full-roster no-target negative separately:
    // source word94 equality excludes every sphere, while all geometry,
    // health, ownership, arena generations and RNG remain untouched.
    let sphere_fixture = session.world_objects().spheres().to_vec();
    let generations = sphere_fixture
        .iter()
        .map(|sphere| {
            (
                sphere.source_entity_index,
                session
                    .world_objects()
                    .slot_generation(sphere.source_entity_index),
            )
        })
        .collect::<Vec<_>>();
    let rng = session.world_objects().source_rng.clone();
    for sphere in &mut session.fixture_world_objects_mut().spheres {
        sphere.player_entity_index = source_id_entity_index;
    }
    {
        let economy = session.world_objects();
        for (before, after) in sphere_fixture.iter().zip(economy.spheres()) {
            assert_eq!(
                (
                    after.position,
                    after.life,
                    after.mana,
                    after.owner_entity_index
                ),
                (
                    before.position,
                    before.life,
                    before.mana,
                    before.owner_entity_index
                )
            );
        }
        for (slot, generation) in generations {
            assert_eq!(economy.slot_generation(slot), generation);
        }
        assert_eq!(economy.source_rng, rng);
        assert!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                &economy.spheres,
                next_probe,
            )
            .is_none(),
            "the complete authored roster now satisfies the raw-relation exclusion"
        );
    }
    session.fixture_world_objects_mut().slots.free_slots = free_after_flyer;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "the next ordinary callback takes the established no-target branch"
    );
    let ordinary_next_callback = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("ordinary callback keeps the no-longer-contacting flyer live");
    assert!(ordinary_next_callback.active);
    assert_eq!(
        ordinary_next_callback.life,
        life_before_contact.wrapping_sub(1),
        "after leaving target contact, the ordinary no-target branch resumes its signed life decrement"
    );
    assert!(
        session.world_objects().possession_effects().is_empty(),
        "a fresh callback does not synthesize a second forced target impact"
    );

    let mut retired_from_expiry = false;
    for _ in 0..=usize::try_from(life_before_contact)
        .expect("possession fixture lifetime is non-negative")
    {
        if !session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot)
        {
            retired_from_expiry = true;
            break;
        }
    }
    assert!(
        retired_from_expiry,
        "the ordinary no-target lifetime eventually allocates its one model-12 effect"
    );
    let retired = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("disabled flyer remains represented until the next prologue");
    assert!(!retired.active);
    assert!(
        session.world_objects().map_chains().is_linked(projectile_slot),
        "DisableEntityDrawing leaves the disabled source row map-linked in this pass"
    );
    assert!(
        !session.world_objects().slots.free_slots.contains(&projectile_slot),
        "disabled source slot remains unavailable before the next prologue"
    );
    assert_eq!(
        session
            .world_objects()
            .possession_effects()
            .iter()
            .find(|effect| effect.projectile_entity_index == projectile_slot)
            .expect("eventual no-target expiry creates one model-12 effect")
            .position
            .z,
        target.position.z.wrapping_add(target.collision_yaw),
        "model-12 is created at the shifted contact position"
    );

    session
        .fixture_world_objects_mut()
        .reclaim_possession_rows_at_source_boundary();
    assert!(session.world_objects().possession_projectiles().is_empty());
    assert!(
        !session.world_objects().map_chains().is_linked(projectile_slot),
        "the following source-pass prologue alone unlinks the disabled flyer"
    );
    assert!(
        session.world_objects().slots.free_slots.contains(&projectile_slot),
        "the following source-pass prologue alone releases the slot"
    );
}

#[test]
fn level_two_possession_expiry_retries_model12_allocation() {
    let mut session = level_two_possession_lifecycle_session();
    let source_id_entity_index = session.state.entity_index;
    let no_target_position = Position {
        x: 32_000,
        y: 32_000,
        z: 30_000,
    };
    let projectile_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            no_target_position,
            source_id_entity_index,
            116,
            0,
            0,
            -POSSESSION_PROJECTILE_SPEED,
            no_target_position,
        )
        .expect("source arena admits possession flyer");
    {
        let mut economy = session.fixture_world_objects_mut();
        let projectile = {
            let projectile = economy
                .possession_projectiles
                .iter_mut()
                .find(|projectile| projectile.source_entity_index == projectile_slot)
                .expect("spawned possession flyer");
            projectile.position = no_target_position;
            projectile.actual_speed = 0;
            projectile.life = 0;
            *projectile
        };
        assert!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                &economy.spheres,
                projectile,
            )
            .is_none(),
            "expiry fixture is outside every eligible model-39 collision volume"
        );
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: projectile_slot,
                active: true,
                x: no_target_position.x,
                y: no_target_position.y,
            })
            .expect("expiry flyer source slot links to the live map");
    }
    let free_after_flyer = session.world_objects().slots.free_slots.clone();
    session.fixture_world_objects_mut().slots.free_slots.clear();

    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "expired flyer remains live when model-12 allocation fails"
    );
    let retry = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("failed expiry retains flyer");
    assert_eq!(
        retry.life, -1,
        "no-target expiry decrements before allocation"
    );
    assert!(session.world_objects().possession_effects().is_empty());

    session.fixture_world_objects_mut().slots.free_slots = free_after_flyer;
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "the expiry branch retries model-12 allocation on its next callback"
    );
    assert!(
        session
            .world_objects()
            .possession_effects()
            .iter()
            .any(|effect| effect.projectile_entity_index == projectile_slot),
        "no-target expiry produces the same typed model-12 effect"
    );
}

#[test]
fn level_two_possession_strict_terrain_and_cave_clamps_still_decrement_life() {
    fn assert_no_target_clamp_steps_lifetime(
        session: &mut Mc2Simulation,
        position: Position,
        expected_z: i16,
        boundary_case: &str,
    ) {
        let source_id_entity_index = session.state.entity_index;
        let projectile_slot = session
            .fixture_world_objects_mut()
            .spawn_possession_projectile(
                position,
                source_id_entity_index,
                116,
                0,
                0,
                -POSSESSION_PROJECTILE_SPEED,
                position,
            )
            .expect("source arena admits possession flyer");
        {
            let mut economy = session.fixture_world_objects_mut();
            let projectile = {
                let projectile = economy
                    .possession_projectiles
                    .iter_mut()
                    .find(|projectile| projectile.source_entity_index == projectile_slot)
                    .expect("spawned possession flyer");
                projectile.position = position;
                projectile.actual_speed = 0;
                projectile.life = 4;
                *projectile
            };
            assert!(
                first_possession_target_sphere_slot(
                    &economy.map_chains,
                    &economy.spheres,
                    projectile,
                )
                .is_none(),
                "{boundary_case} fixture is outside every eligible model-39 collision volume"
            );
            economy
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: projectile_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .expect("contact flyer source slot links to the live map");
        }

        assert!(
            session
                .fixture_world_objects_mut()
                .step_possession_projectile_slot(projectile_slot),
            "an initial {boundary_case} clamp keeps the no-target flyer live"
        );
        let stepped = session
            .world_objects()
            .possession_projectiles()
            .iter()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .copied()
            .expect("clamped flyer remains live after its ordinary callback");
        assert!(stepped.active);
        assert_eq!(
            stepped.life, 3,
            "{boundary_case} clamps still take the signed no-target life decrement"
        );
        assert_eq!(
            stepped.position.z, expected_z,
            "{boundary_case} applies only its strict source Z clamp"
        );
        assert!(
            !session
                .world_objects()
                .possession_effects()
                .iter()
                .any(|effect| effect.projectile_entity_index == projectile_slot),
            "{boundary_case} does not manufacture model 12 before target, post-scan conflict, or expiry"
        );
    }

    let contact_position = Position {
        x: 32_128,
        y: 32_000,
        z: 1_599,
    };
    let mut ground_session = level_two_possession_lifecycle_session();
    ground_session
        .canonical_terrain_mut()
        .planes
        .ground_heights
        .fill(50);
    assert_no_target_clamp_steps_lifetime(
        &mut ground_session,
        contact_position,
        1_600,
        "below ground",
    );
    assert_no_target_clamp_steps_lifetime(
        &mut ground_session,
        Position {
            z: 1_600,
            ..contact_position
        },
        1_600,
        "equal ground",
    );

    let mut cave_session = level_two_possession_lifecycle_session();
    {
        let terrain = cave_session.canonical_terrain_mut();
        terrain.map_type = MapType::Cave;
        terrain.planes.ground_heights.fill(0);
        terrain.planes.secondary_heights.fill(255);
    }
    let cave_limit = 8_160_i16.wrapping_sub(POSSESSION_PROJECTILE_COLLISION_HALF_HEIGHT);
    assert_no_target_clamp_steps_lifetime(
        &mut cave_session,
        Position {
            z: 8_000,
            ..contact_position
        },
        cave_limit,
        "above cave limit",
    );
    assert_no_target_clamp_steps_lifetime(
        &mut cave_session,
        Position {
            z: cave_limit,
            ..contact_position
        },
        cave_limit,
        "equal cave limit",
    );
}

#[test]
fn level_two_possession_searches_class0_then_class1_cells_before_first_target() {
    let mut session = level_two_possession_lifecycle_session();
    let source_id_entity_index = session.state.entity_index;
    let projectile_position = Position {
        x: 32_000,
        y: 32_000,
        z: 30_000,
    };
    let projectile_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            projectile_position,
            source_id_entity_index,
            116,
            0,
            0,
            -POSSESSION_PROJECTILE_SPEED,
            projectile_position,
        )
        .expect("source arena admits possession flyer");
    {
        let mut economy = session.fixture_world_objects_mut();
        let projectile = economy
            .possession_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("spawned possession flyer");
        projectile.position = projectile_position;
        projectile.actual_speed = 0;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: projectile_slot,
                active: true,
                x: projectile_position.x,
                y: projectile_position.y,
            })
            .expect("projectile source row links to the live map");
    }
    let class1_only_position = Position {
        x: projectile_position.x.wrapping_sub(1),
        ..projectile_position
    };
    let class1_only = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 23, class1_only_position)
        .expect("source arena admits west-neighbour class-1 candidate");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let candidate = economy_view
            .spheres
            .iter_mut()
            .find(|sphere| {
                sphere.source_entity_index == class1_only.source_entity_index
                    && sphere.position == class1_only_position
            })
            .expect("west-neighbour class-1 candidate remains mutable");
        candidate.id = 0xfeed;
        candidate.player_entity_index = source_id_entity_index.wrapping_add(1);
    }
    let projectile = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .copied()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .expect("live possession flyer");
    let mut economy = session.world_objects();
    assert!(
        source_map_search_slots(
            economy.map_chains(),
            projectile_position,
            &MANA_SPHERE_SEARCH_OFFSETS,
        )
        .contains(&class1_only.source_entity_index),
        "the discriminating candidate is visible to the class-1 sphere walk"
    );
    assert!(
        source_map_search_slots(
            economy.map_chains(),
            projectile_position,
            &POSSESSION_PROJECTILE_SEARCH_OFFSETS,
        )
        .contains(&class1_only.source_entity_index),
        "sub_108B0's width-derived class-1 envelope includes the west neighbour"
    );
    assert_eq!(
        first_possession_target_sphere_slot(
            economy.map_chains(),
            economy.spheres(),
            projectile
        ),
        Some(class1_only.source_entity_index),
        "an eligible class-1 model-39 is a Possession target when class 0 is empty"
    );

    let class0_first = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 23, projectile_position)
        .expect("source arena admits first class-0 candidate");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let candidate = economy_view
            .spheres
            .iter_mut()
            .find(|sphere| {
                sphere.source_entity_index == class0_first.source_entity_index
                    && sphere.position == projectile_position
            })
            .expect("class-0 candidate remains mutable");
        candidate.id = 0xbeef;
        candidate.player_entity_index = source_id_entity_index.wrapping_add(1);
    }
    let mut economy = session.world_objects();
    assert!(
        source_map_search_slots(
            economy.map_chains(),
            projectile_position,
            &POSSESSION_PROJECTILE_SEARCH_OFFSETS,
        )
        .contains(&class0_first.source_entity_index),
        "first class-0 candidate must be in the possession envelope"
    );
    assert_eq!(
        first_possession_target_sphere_slot(
            economy.map_chains(),
            economy.spheres(),
            projectile
        ),
        Some(class0_first.source_entity_index),
        "class-0 map cells retain source search priority over class-1 cells"
    );
}

#[test]
fn level_two_possession_guidance_acquires_once_turns_then_keeps_stale_slot() {
    let mut session = level_two_possession_lifecycle_session();
    let baseline_hash = session.world_objects().reset_hash();
    let source_id_entity_index = session.state.entity_index;
    let projectile_position = Position {
        x: 32_000,
        y: 32_000,
        z: 24_000,
    };
    let first_position = Position {
        x: projectile_position.x.wrapping_sub(128),
        y: projectile_position.y.wrapping_sub(2_000),
        z: projectile_position.z,
    };
    let second_position = Position {
        x: projectile_position.x.wrapping_add(128),
        ..first_position
    };
    let first = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 65, first_position)
        .expect("first equal-score model-39 guidance target");
    let second = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 65, second_position)
        .expect("second equal-score model-39 guidance target");
    assert!(first.source_entity_index < second.source_entity_index);
    for slot in [first.source_entity_index, second.source_entity_index] {
        let mut economy_view = session.fixture_world_objects_mut();
        let sphere = economy_view
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == slot)
            .expect("guidance candidate remains represented");
        sphere.player_entity_index = source_id_entity_index.wrapping_add(1);
        // Vertical settling does not imply horizontal rest on sloped
        // terrain; Possession must use the sphere's current position.
        sphere.velocity_x = 32;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
    }
    session
        .fixture_world_objects_mut()
        .rebuild_possession_guidance_source_slots();
    let projectile_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            projectile_position,
            source_id_entity_index,
            116,
            0,
            0,
            0,
            projectile_position,
        )
        .expect("guided Possession flyer allocation");
    {
        let mut economy_view = session.fixture_world_objects_mut();
        let projectile = economy_view
            .possession_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("guided flyer remains represented");
        assert_eq!(projectile.position, projectile_position);
    }
    let before_first = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("guided flyer before first callback");
    let first_target_top = possession_guidance_target_top(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == first.source_entity_index)
            .expect("lower-slot guidance target"),
    );
    let expected_first_angles = projectile_guidance_angles(before_first.position, first_target_top);
    let mut expected_first_position = before_first.position;
    crate::move_entity(
        &mut expected_first_position,
        expected_first_angles.0,
        expected_first_angles.1,
        before_first.actual_speed,
    );

    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "the first guided callback remains in flight"
    );
    let after_first = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("guided flyer after first callback");
    assert!(after_first.acquisition_attempted);
    assert_eq!(
        after_first.target_source_entity_index, first.source_entity_index,
        "strict-lower equal-score selection retains the lower source slot"
    );
    assert_eq!((after_first.roll, after_first.fov), expected_first_angles);
    assert_eq!((after_first.yaw, after_first.pitch), expected_first_angles);
    assert_eq!(
        after_first.position, expected_first_position,
        "first acquisition copies desired angles before the first move"
    );

    let moved_target_position = Position {
        x: after_first.position.x.wrapping_add(2_000),
        y: after_first.position.y.wrapping_sub(400),
        z: after_first.position.z,
    };
    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == first.source_entity_index)
        .expect("selected guidance target before second callback")
        .position = moved_target_position;
    let moved_target_top = possession_guidance_target_top(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == first.source_entity_index)
            .expect("moved guidance target"),
    );
    let expected_second_angles = projectile_guidance_angles(after_first.position, moved_target_top);
    let expected_second_yaw = after_first.yaw.wrapping_add(turn_toward(
        after_first.yaw,
        expected_second_angles.0,
        PROJECTILE_ACQUISITION_ANGLE,
    )) & 0x07ff;
    let expected_second_pitch = after_first.pitch.wrapping_add(turn_toward(
        after_first.pitch,
        expected_second_angles.1,
        PROJECTILE_ACQUISITION_ANGLE,
    )) & 0x07ff;
    assert_ne!(
        expected_second_yaw, expected_second_angles.0,
        "the moved target requires a capped rather than snapping yaw turn"
    );
    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "the second guided callback remains in flight"
    );
    let after_second = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("guided flyer after second callback");
    assert_eq!(
        (after_second.roll, after_second.fov),
        expected_second_angles
    );
    assert_eq!(after_second.yaw, expected_second_yaw);
    assert_eq!(after_second.pitch, expected_second_pitch);

    session
        .fixture_world_objects_mut()
        .spheres
        .iter_mut()
        .find(|sphere| sphere.source_entity_index == first.source_entity_index)
        .expect("selected target before reclaim")
        .active = false;
    session.fixture_world_objects_mut().reclaim_inactive_slots();
    let stale_target_top = session
        .world_objects()
        .possession_guidance_stale_records
        .get(&first.source_entity_index)
        .copied()
        .expect("source fixed-slot record survives model-39 reclamation");
    let expected_stale_angles = projectile_guidance_angles(after_second.position, stale_target_top);
    let _ = session
        .fixture_world_objects_mut()
        .step_possession_projectile_slot(projectile_slot);
    let after_reclaim = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("guided flyer remains represented after target reclaim");
    assert!(after_reclaim.acquisition_attempted);
    assert_eq!(
        after_reclaim.target_source_entity_index, first.source_entity_index,
        "a stale source relation never reacquires the remaining candidate"
    );
    assert_ne!(
        after_reclaim.target_source_entity_index, second.source_entity_index,
        "candidate B cannot replace the one-shot source relation"
    );
    assert_eq!(
        (after_reclaim.roll, after_reclaim.fov),
        expected_stale_angles,
        "a reclaimed source slot continues steering through its stale fixed record"
    );

    let replacement_position = Position {
        x: after_reclaim.position.x.wrapping_add(600),
        y: after_reclaim.position.y.wrapping_sub(1_500),
        z: after_reclaim.position.z.wrapping_add(37),
    };
    let replacement_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            replacement_position,
            source_id_entity_index,
            116,
            0,
            0,
            0,
            Position {
                z: replacement_position.z.wrapping_add(999),
                ..replacement_position
            },
        )
        .expect("released guidance slot can be overwritten by an ordinary model-1 NewEvent");
    assert_eq!(replacement_slot, first.source_entity_index);
    let replacement_top = replacement_position;
    let expected_replacement_angles =
        projectile_guidance_angles(after_reclaim.position, replacement_top);
    let _ = session
        .fixture_world_objects_mut()
        .step_possession_projectile_slot(projectile_slot);
    let after_reuse = session
        .world_objects()
        .possession_projectiles()
        .iter()
        .find(|projectile| projectile.source_entity_index == projectile_slot)
        .copied()
        .expect("guided flyer follows the reused source record");
    assert_eq!(
        (after_reuse.roll, after_reuse.fov),
        expected_replacement_angles,
        "slot reuse changes the existing relation's desired angles without reacquisition"
    );
    assert!(after_reuse.acquisition_attempted);
    assert_eq!(after_reuse.target_source_entity_index, replacement_slot);
    assert_ne!(session.world_objects().reset_hash(), baseline_hash);
    session.reset();
    assert_eq!(session.world_objects().reset_hash(), baseline_hash);
}

#[test]
fn level_two_possession_holder_charges_once_then_clears_positive_cooldown_regen() {
    let mut session = level_two_possession_lifecycle_session();
    let player_slot = session.state.entity_index;
    let holder_index = 116;
    let (activation_value, mana_cost) = {
        let mut shared_view = session.fixture_shared_spells_mut();
        let holder = shared_view
            .dynamic_pickups
            .iter_mut()
            .find(|holder| holder.index == holder_index)
            .expect("ordinary Level 2 Possession holder");
        let activation_value = i16::try_from(holder.activation_value)
            .expect("ordinary Possession activation value fits signed source field");
        holder.active = true;
        holder.active_value = activation_value;
        holder.life = 0;
        (activation_value, holder.mana_cost)
    };
    assert!(mana_cost > 0, "fixture retains a positive source mana cost");
    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_entity.mana_regen = 37;
        shared.player_entity.record[140..144].copy_from_slice(&37_i32.to_le_bytes());
        let player_index = shared.player_entity.index;
        for entity in &mut shared.player_entities {
            if entity.index == player_index {
                entity.mana_regen = 37;
                entity.record[140..144].copy_from_slice(&37_i32.to_le_bytes());
            }
        }
    }
    session.arena.entities[usize::from(player_slot)].set_mana_regen(37);

    session.step_possession_holder_source_slot(holder_index);
    assert_eq!(
        session.shared_spells().player_entity.mana_regen,
        -mana_cost,
        "the activation tick applies the one source mana charge"
    );
    assert_eq!(
        session
            .shared_spells()
            .dynamic_pickups
            .iter()
            .find(|holder| holder.index == holder_index)
            .expect("active possession holder after source callback")
            .active_value,
        activation_value - 1,
        "spawn attempt still precedes the source countdown decrement"
    );
    assert_eq!(
        session
            .world_objects()
            .possession_projectiles()
            .iter()
            .filter(|projectile| projectile.holder_entity_index == holder_index)
            .count(),
        1,
        "the activation tick creates exactly one possession flyer"
    );

    {
        let mut shared = session.fixture_shared_spells_mut();
        shared.player_entity.mana_regen = 37;
        shared.player_entity.record[140..144].copy_from_slice(&37_i32.to_le_bytes());
        let player_index = shared.player_entity.index;
        for entity in &mut shared.player_entities {
            if entity.index == player_index {
                entity.mana_regen = 37;
                entity.record[140..144].copy_from_slice(&37_i32.to_le_bytes());
            }
        }
    }
    session.arena.entities[usize::from(player_slot)].set_mana_regen(37);
    session.step_possession_holder_source_slot(holder_index);
    assert_eq!(
        session.shared_spells().player_entity.mana_regen,
        0,
        "a positive regeneration value is cleared on a later active cooldown tick"
    );
    assert_eq!(
        session
            .world_objects()
            .possession_projectiles()
            .iter()
            .filter(|projectile| projectile.holder_entity_index == holder_index)
            .count(),
        1,
        "cooldown ticks do not create a second possession flyer"
    );
}

#[test]
fn level_two_possession_effect_writes_every_overlapping_live_sphere_mailbox() {
    let mut session = level_two_possession_lifecycle_session();
    let source_id_entity_index = session.state.entity_index;
    let probe_position = Position {
        x: 32_000,
        y: 32_000,
        z: 0,
    };
    let collision_position = Position {
        z: session.canonical_terrain().ground_height(probe_position),
        ..probe_position
    };
    let first = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 23, collision_position)
        .expect("first map-linked model-39 source for Possession effect fan-out");
    let second = session
        .fixture_world_objects_mut()
        .allocate_authored_model39(0, 23, collision_position)
        .expect("second live model-39 source in the same effect volume");
    for (sphere_slot, fixture_id) in [
        (first.source_entity_index, 0xfeed_0001),
        (second.source_entity_index, 0xfeed_0002),
    ] {
        let mut economy_view = session.fixture_world_objects_mut();
        let sphere = economy_view
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .expect("map-linked fan-out fixture remains mutable");
        sphere.id = fixture_id;
        sphere.player_entity_index = source_id_entity_index.wrapping_add(1);
    }
    let projectile_slot = session
        .fixture_world_objects_mut()
        .spawn_possession_projectile(
            collision_position,
            source_id_entity_index,
            116,
            0,
            0,
            -POSSESSION_PROJECTILE_SPEED,
            collision_position,
        )
        .expect("source arena admits possession flyer");
    {
        let mut economy = session.fixture_world_objects_mut();
        let projectile = economy
            .possession_projectiles
            .iter_mut()
            .find(|projectile| projectile.source_entity_index == projectile_slot)
            .expect("spawned possession flyer");
        projectile.position = collision_position;
        projectile.actual_speed = 0;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: projectile_slot,
                active: true,
                x: collision_position.x,
                y: collision_position.y,
            })
            .expect("flyer source slot links to the live map");
    }
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "a real model-39 target creates model-12 through the flyer callback"
    );
    let effect_slot = session
        .world_objects()
        .possession_effects()
        .iter()
        .find(|effect| effect.projectile_entity_index == projectile_slot)
        .expect("target collision effect")
        .source_entity_index;
    assert!(
        session
            .fixture_world_objects_mut()
            .step_possession_effect_slot(effect_slot),
        "first model-12 callback remains live after mailbox writes"
    );
    for sphere_slot in [first.source_entity_index, second.source_entity_index] {
        let sphere = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .expect("overlapping map-linked model-39 source");
        assert_eq!(
            sphere.incoming_owner_entity_index, source_id_entity_index,
            "model-12 writes its source id to every overlapping sphere, not only its collision target"
        );
        assert_eq!(sphere.incoming_possession_payload, 0);
    }
}

#[test]
fn level_two_possession_new_rows_follow_the_remaining_ascending_source_cursor() {
    fn run_case(target_after_projectile: bool) -> (u16, u16, u16, u16) {
        let mut session = level_two_possession_lifecycle_session();
        // Let the owned Level 2 bootstrap materialize its pre-existing
        // source rows first. The cursor cases below then isolate a real
        // later `NewEvent` insertion without competing with unrelated
        // first-pass authored constructors.
        session.step_level2_source_pass(0);
        let source_id_entity_index = session.state.entity_index;
        let mut static_route_slots = BTreeSet::from([source_id_entity_index, 38_u16, 75_u16]);
        static_route_slots.extend(
            session
                .shared_spells
                .dynamic_pickups
                .iter()
                .filter(|holder| {
                    holder.active
                        && holder.class == 15
                        && holder.model == POSSESSION_SPELL_FAMILY
                        && holder.action == POSSESSION_SPELL_FAMILY.saturating_mul(3)
                })
                .map(|holder| holder.index),
        );
        static_route_slots.extend(
            session
                .arena
                .entities
                .iter()
                .filter(|entity| {
                    entity.active && entity.class == 3 && entity.model == 1 && entity.action == 1
                })
                .map(|entity| entity.index),
        );
        static_route_slots.extend(session.bad_stones.iter().map(|stone| stone.entity.index));
        static_route_slots.extend(
            session
                .ordinary
                .houses()
                .iter()
                .map(|house| house.entity_index),
        );
        static_route_slots.extend(
            session
                .ordinary
                .villagers()
                .iter()
                .map(|villager| villager.entity_index),
        );
        static_route_slots.extend(
            session
                .ordinary
                .dolmens()
                .iter()
                .map(|dolmen| dolmen.entity.index),
        );
        static_route_slots.extend(
            session
                .world_objects()
                .castle()
                .filter(|castle| castle.active)
                .map(|castle| castle.source_entity_index),
        );
        static_route_slots.extend(LEVEL_TWO_GOAT_INDICES);
        let mut slots = session
            .world_objects()
            .slots.free_slots
            .iter()
            .copied()
            .filter(|slot| !static_route_slots.contains(slot))
            .collect::<Vec<_>>();
        slots.sort_unstable();
        assert!(
            slots.len() >= 3,
            "fixture provides three non-static source slots for cursor ordering"
        );
        let (projectile_slot, effect_slot, target_slot) = if target_after_projectile {
            (slots[0], slots[1], slots[2])
        } else {
            (slots[1], slots[2], slots[0])
        };
        let mut position = Position {
            x: 30_000,
            y: 30_000,
            z: 0,
        };
        position.z = session.canonical_terrain().ground_height(position);
        {
            let mut economy = session.fixture_world_objects_mut();
            economy.spheres.push(ManaSphere {
                id: u32::from(target_slot),
                source_entity_index: target_slot,
                action: 41,
                entity_rng: 0,
                position,
                velocity_x: 0,
                velocity_y: 0,
                vertical_velocity: 0,
                yaw: 0,
                roll: 0,
                actual_speed: 32,
                max_life: 300,
                life: 300,
                mana: 512,
                particle_index: 53,
                collision_yaw: 28,
                collision_pitch: 28,
                collision_roll: 28,
                collision_fov: 28,
                owner_entity_index: 0,
                player_entity_index: 0,
                incoming_owner_entity_index: 0,
                incoming_possession_payload: 0,
                ordinary_damage_payload: 0,
                ordinary_damage_owner: 0,
                attraction_source_entity_index: 0,
                attraction_step: 0,
                attraction_distance_high: 0,
                assigned_carrier_id: 0,
                assigned_defender_slot: 0,
                // NewAdd0A27 carries source collision bit8 and map bit4.
                control_flags: 12,
                phase: 0,
                active: true,
                pending_delete: false,
            });
            economy
                .possession_projectiles
                .push(PossessionProjectileRow {
                    source_entity_index: projectile_slot,
                    entity_rng: 0,
                    pending_damage: 0,
                    pending_attacker_entity_index: 0,
                    source_id_entity_index,
                    holder_entity_index: 116,
                    source_class: POSSESSION_PROJECTILE_CLASS,
                    source_model: POSSESSION_PROJECTILE_MODEL,
                    action: POSSESSION_PROJECTILE_ACTION,
                    output_class: POSSESSION_IMPACT_CLASS,
                    output_model: POSSESSION_IMPACT_MODEL,
                    source_mana: 0,
                    source_dword_10: 0,
                    target_source_entity_index: 0,
                    acquisition_attempted: false,
                    threat_accounted: false,
                    position,
                    axis_position: position,
                    yaw: 0,
                    pitch: 0,
                    roll: 0,
                    fov: 0,
                    actual_speed: 0,
                    minimum_speed: POSSESSION_PROJECTILE_SPEED,
                    life: POSSESSION_PROJECTILE_LIFETIME_TICKS,
                    max_life: POSSESSION_PROJECTILE_LIFETIME_TICKS,
                    phase: 0,
                    active: true,
                });
            economy
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: target_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .expect("synthetic model-39 is map-linked in source order");
            economy
                .map_chains
                .sync_entity(RenderableMapSeed {
                    entity_index: projectile_slot,
                    active: true,
                    x: position.x,
                    y: position.y,
                })
                .expect("synthetic possession flyer is map-linked in source order");
            // `allocate_slot` pops the last element. Force the effect
            // into the source slot between or after the two existing rows
            // without changing the actual flyer/effect constructor.
            economy.slots.free_slots = vec![effect_slot];
            let projectile = economy
                .possession_projectiles
                .iter()
                .find(|projectile| projectile.source_entity_index == projectile_slot)
                .copied()
                .expect("synthetic possession flyer remains live before source pass");
            assert_eq!(
                first_possession_target_sphere_slot(
                    &economy.map_chains,
                    &economy.spheres,
                    projectile,
                ),
                Some(target_slot),
                "the controlled source-map fixture has one eligible collision target"
            );
            assert!(
                economy
                    .live_arena_cursor_rows()
                    .iter()
                    .any(|row| row.source_slot == projectile_slot),
                "the controlled flyer is visible to the initial dynamic cursor"
            );
        }

        session.step_level2_source_pass(1);
        let sphere_after_first = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .expect("target sphere remains in the source arena after first pass");
        let owner_after_first = sphere_after_first.owner_entity_index;
        let mailbox_after_first = sphere_after_first.incoming_owner_entity_index;
        assert!(
            session
                .world_objects()
                .possession_effects()
                .iter()
                .any(|effect| effect.source_entity_index == effect_slot),
            "real collision allocation consumes the forced effect slot"
        );
        session.step_level2_source_pass(2);
        let owner_after_second = session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == target_slot)
            .expect("target sphere remains in the source arena after second pass")
            .owner_entity_index;
        (
            source_id_entity_index,
            owner_after_first,
            mailbox_after_first,
            owner_after_second,
        )
    }

    let (source_id, higher_owner, higher_mailbox, higher_owner_next) = run_case(true);
    assert_eq!(
        higher_owner, source_id,
        "S>E consumes the model-12 mailbox in the same source pass"
    );
    assert_eq!(
        higher_mailbox, 0,
        "same-pass sphere action clears its mailbox"
    );
    assert_eq!(higher_owner_next, source_id);

    let (source_id, lower_owner, lower_mailbox, lower_owner_next) = run_case(false);
    assert_ne!(
        lower_owner, source_id,
        "S<E has already passed its model-39 action when the effect is born"
    );
    assert_eq!(
        lower_mailbox, source_id,
        "S<E receives the source-id mailbox but cannot consume it early"
    );
    assert_eq!(
        lower_owner_next, source_id,
        "the following ascending source pass consumes the deferred mailbox"
    );
}

#[test]
fn level_two_possession_claim_can_handoff_to_later_castle_root_in_the_same_pass() {
    let mut session = level_two_possession_lifecycle_session();
    let owner_entity_index = session.state.entity_index;
    let position = Position {
        x: 32_000,
        y: 32_000,
        z: 0,
    };
    let position = Position {
        z: session.canonical_terrain().ground_height(position),
        ..position
    };
    let mut slots = session.world_objects().slots.free_slots.clone();
    slots.retain(|slot| *slot != owner_entity_index);
    slots.sort_unstable();
    let [effect_slot, projectile_slot, sphere_slot, castle_slot] =
        slots[..4].try_into().expect("four ordered dynamic slots");

    session.fixture_world_objects_mut().slots.free_slots = vec![castle_slot];
    assert_eq!(
        session
            .fixture_world_objects_mut()
            .build_castle(position, owner_entity_index),
        Some(castle_slot)
    );
    session
        .fixture_world_objects_mut()
        .castle
        .first_mut()
        .expect("stage-one Castle")
        .phase = 0;

    session.fixture_world_objects_mut().slots.free_slots = vec![sphere_slot];
    let sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(101, position, 0, 0x1234, 500, 0)
        .expect("neutral Archer death sphere");
    assert_eq!(sphere_id, u32::from(sphere_slot));
    let sphere_generation = session.world_objects().slot_generation(sphere_slot);
    {
        let mut economy = session.fixture_world_objects_mut();
        let sphere = economy
            .spheres
            .iter_mut()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .expect("neutral sphere remains mutable");
        sphere.position = position;
        sphere.velocity_x = 0;
        sphere.velocity_y = 0;
        sphere.vertical_velocity = 0;
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: sphere_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("neutral sphere remains map-linked");
    }

    session.fixture_world_objects_mut().slots.free_slots = vec![projectile_slot];
    assert_eq!(
        session.fixture_world_objects_mut().spawn_possession_projectile(
            position,
            owner_entity_index,
            116,
            0,
            0,
            0,
            position,
        ),
        Some(projectile_slot)
    );
    {
        let mut economy = session.fixture_world_objects_mut();
        let projectile = {
            let projectile = economy
                .possession_projectiles
                .iter_mut()
                .find(|projectile| projectile.source_entity_index == projectile_slot)
                .expect("Possession flyer remains mutable before contact");
            projectile.position = position;
            projectile.actual_speed = 0;
            *projectile
        };
        economy
            .map_chains
            .sync_entity(RenderableMapSeed {
                entity_index: projectile_slot,
                active: true,
                x: position.x,
                y: position.y,
            })
            .expect("Possession flyer remains map-linked");
        economy.slots.free_slots = vec![effect_slot];
        assert_eq!(
            first_possession_target_sphere_slot(
                &economy.map_chains,
                &economy.spheres,
                projectile,
            ),
            Some(sphere_slot),
            "the controlled contact fixture exposes the neutral sphere to the flyer"
        );
    }
    assert!(
        !session
            .fixture_world_objects_mut()
            .step_possession_projectile_slot(projectile_slot),
        "strict contact allocates the real model-12 effect"
    );
    assert!(
        session
            .world_objects()
            .possession_effects()
            .iter()
            .any(|effect| effect.source_entity_index == effect_slot)
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_ne!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .expect("same-pass handoff retains the hidden source row")
            .vertical_velocity,
        0,
        "the ordinary sphere callback advances vertical physics before the handoff"
    );
    let events = session.world_objects().events();
    let claim_index = events
        .iter()
        .position(|event| {
            matches!(
                event,
                EconomyEvent::ManaSphereClaimed {
                    sphere_id: event_sphere,
                    owner_entity_index: event_owner,
                } if *event_sphere == sphere_id && *event_owner == owner_entity_index
            )
        })
        .expect("Possession mailbox is consumed before later Castle upkeep");
    let collect_index = events
        .iter()
        .position(|event| {
            matches!(
                event,
                EconomyEvent::ManaSphereCollected {
                    sphere_id: event_sphere,
                    carrier_id,
                    mana: 500,
                } if *event_sphere == sphere_id && *carrier_id == u32::from(castle_slot)
            )
        })
        .expect("later Castle root collects the newly claimed sphere in the same pass");
    assert!(claim_index < collect_index);
    assert_eq!(
        session.world_objects().castle().map(|castle| castle.mana),
        Some(500)
    );
    let hidden = session
        .world_objects()
        .spheres()
        .iter()
        .find(|sphere| sphere.source_entity_index == sphere_slot)
        .expect("callback-hidden sphere remains allocated through the pass");
    assert_eq!(
        (hidden.owner_entity_index, hidden.player_entity_index),
        (owner_entity_index, owner_entity_index)
    );
    assert!(hidden.pending_delete);
    assert_ne!(hidden.control_flags & ENTITY_DRAW_DISABLED_BIT, 0);

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(
        !session
            .world_objects()
            .spheres()
            .iter()
            .any(|sphere| sphere.source_entity_index == sphere_slot)
    );
    assert!(!session.world_objects().map_chains().is_linked(sphere_slot));
    assert!(session.world_objects().slots.free_slots.contains(&sphere_slot));

    session.fixture_world_objects_mut().slots.free_slots = vec![sphere_slot];
    let replacement_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(202, position, 0, 0x4321, 300, 0)
        .expect("reclaimed numeric slot admits a later sphere generation");
    assert_eq!(replacement_id, sphere_id);
    assert!(session.world_objects().slot_generation(sphere_slot) > sphere_generation);
    assert_eq!(
        session
            .world_objects()
            .spheres()
            .iter()
            .find(|sphere| sphere.source_entity_index == sphere_slot)
            .map(|sphere| sphere.mana),
        Some(300)
    );
    assert!(session.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::ManaSphereCollected {
                sphere_id: event_sphere,
                mana: 500,
                ..
            } if *event_sphere == sphere_id
        )
    }));
    assert!(session.world_objects().events().iter().any(|event| {
        matches!(
            event,
            EconomyEvent::ManaSphereSpawned {
                sphere_id: event_sphere,
                source_entity_index: 202,
                mana: 300,
            } if *event_sphere == sphere_id
        )
    }));
}

#[test]
fn level_two_house_possession_reaches_castle_projection_at_next_source_boundary() {
    let gameplay_cache = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../private/generated/level2-day-owner-cache/components/gameplay");
    let inspection =
        NativeWorld::inspect_level2_with_owner_cache(&level_two_fixture_path(), &gameplay_cache)
            .expect("qualified Level 2 package");
    let mut session = inspection
        .level2_reset_session()
        .expect("qualified Level 2 production session");
    session.select_campaign_entry_stage();
    assert_eq!(session.world_objects().player_mana(), 1_000);

    let live_house_slots = session
        .ordinary()
        .houses()
        .iter()
        .filter(|house| house.active)
        .map(|house| house.entity_index)
        .collect::<Vec<_>>();
    assert_eq!(live_house_slots, (1_u16..=22).collect::<Vec<_>>());
    let house_slots = session
        .ordinary()
        .houses()
        .iter()
        .filter(|house| house.active && !house.parameter.possession_blocked())
        .map(|house| house.entity_index)
        .collect::<Vec<_>>();
    let house_mana = session
        .session
        .baseline
        .arena
        .objects
        .owner_mana_rows
        .iter()
        .filter(|row| {
            house_slots.contains(&row.source_entity_index)
                && row.source_class == HOUSE_CLASS
                && row.source_model == HOUSE_MODEL
                && row.active
        })
        .map(|row| row.mana)
        .sum::<i32>();
    assert_eq!(house_mana, 2_034);
    assert_eq!(session.world_objects().owner_mana_aggregate(111), 0);

    let castle_position = Position::default();
    let sphere_position = Position {
        x: 10_000,
        y: 10_000,
        z: 0,
    };
    let loaded_sphere_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(901, sphere_position, 0, 0x4321, 7_000, 0)
        .expect("qualified loading sphere");
    let loaded_sphere_slot = u16::try_from(loaded_sphere_id).expect("loading sphere slot");
    assert!(
        session
            .fixture_world_objects_mut()
            .claim_mana_sphere(loaded_sphere_slot, 111)
    );
    let carrier_slot = session
        .fixture_world_objects_mut()
        .spawn_mana_carrier(sphere_position, 111, loaded_sphere_id)
        .expect("qualified loading carrier");
    let castle_slot = session
        .fixture_world_objects_mut()
        .build_castle(castle_position, 111)
        .expect("qualified level-one Castle");
    let castle = session.world_objects().castle().expect("loaded Castle");
    assert_eq!(
        (castle.level, castle.mana, castle.mana_capacity),
        (1, 0, 8_500)
    );
    assert_eq!(castle.phase & 1, (castle_slot as u8) & 1);
    assert!(
        session
            .fixture_world_objects_mut()
            .absorb_sphere_into_carrier(loaded_sphere_slot, carrier_slot)
    );
    assert!(session.fixture_world_objects_mut().return_carrier_to_castle(carrier_slot));
    assert!(
        session
            .fixture_world_objects_mut()
            .step_carrier_to_castle(carrier_slot, castle_position)
    );
    assert_eq!(
        session.world_objects().castle().expect("loaded Castle").mana,
        7_000
    );
    let loaded_castle = session.world_objects().castle().expect("loaded Castle");
    assert!(
        session
            .world_objects()
            .player_mana()
            .saturating_add(loaded_castle.mana)
            < loaded_castle.mana_capacity
    );
    assert!(house_mana.saturating_add(loaded_castle.mana) > loaded_castle.mana_capacity);

    for &house_slot in &house_slots {
        session
            .fixture_ordinary_mut()
            .submit_house_possession(house_slot, 111, 1)
            .expect("qualified House possession mailbox");
    }

    let initial_castle_phase = session.world_objects().castle().expect("initial Castle").phase;
    assert_eq!(initial_castle_phase & 1, (castle_slot as u8) & 1);
    assert_ne!(initial_castle_phase & 1, 0);

    session.step_outer_turn(PlayerCommand::default(), 0);
    let possessed_slots = session
        .dispatch_events()
        .iter()
        .flat_map(|event| match event {
            Mc2DispatchEvent::House { events, .. } => events
                .iter()
                .filter_map(|event| match event {
                    HouseStepEvent::Possessed {
                        entity_index,
                        owner_entity_index,
                        ..
                    } => Some((*entity_index, *owner_entity_index)),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .map(|(source_slot, owner)| {
            assert_eq!(owner, 111);
            source_slot
        })
        .collect::<Vec<_>>();
    assert_eq!(possessed_slots, house_slots);
    // House mailboxes are consumed by this cursor, but sub_60F00's
    // source-boundary projection remains frozen for the rest of the pass.
    assert_eq!(session.world_objects().owner_mana_aggregate(111), 0);
    let first_castle = session.world_objects().castle().expect("first-turn Castle");
    assert_eq!(first_castle.phase & 1, 0);
    let owner_max_before_model39 = session
        .world_objects()
        .owner_max_mana
        .get(&111)
        .copied()
        .expect("player max-mana projection");
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == castle_slot
        )
    }));

    let global_before_model39 = session.world_objects().owner_mana_global();
    let model39_id = session
        .fixture_world_objects_mut()
        .spawn_mana_sphere_from_death(902, sphere_position, 0, 0x5678, 1, 111)
        .expect("qualified owned model-39 negative sphere");
    let model39_slot = u16::try_from(model39_id).expect("model-39 sphere slot");
    assert_eq!(
        session.world_objects().owner_mana_global(),
        global_before_model39,
        "a same-pass model-39 spawn cannot publish sub_60F00's global counter early"
    );
    assert_eq!(session.world_objects().owner_mana_aggregate(111), 0);
    assert_eq!(
        session.world_objects().owner_max_mana.get(&111),
        Some(&owner_max_before_model39)
    );

    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(session.world_objects().owner_mana_aggregate(111), house_mana);
    assert_eq!(
        session.world_objects().owner_max_mana.get(&111),
        Some(&(owner_max_before_model39 + house_mana + 1))
    );
    assert_eq!(
        session.world_objects().owner_mana_global(),
        global_before_model39 + 1
    );
    let castle = session.world_objects().castle().expect("second-turn Castle");
    assert_eq!(castle.mana, 7_000);
    assert_eq!(castle.defender_count, 1);
    let defender_slot = castle.defender_slots[0];
    let defender = session
        .world_objects()
        .castle_children()
        .iter()
        .find(|child| child.source_entity_index == defender_slot)
        .copied()
        .expect("ordinary Castle defender");
    assert_eq!(
        (defender.source_class, defender.model, defender.action),
        (3, 3, 9)
    );
    assert_eq!(defender.target_sphere_slot, castle_slot);
    assert_ne!(defender.target_sphere_slot, model39_slot);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::Castle { source_slot, .. }
                if *source_slot == castle_slot
        )
    }));
    let castle_dispatch_index = session
        .dispatch_events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::Castle { source_slot, .. }
                    if *source_slot == castle_slot
            )
        })
        .expect("ordinary Castle dispatch");
    let defender_dispatch_index = session
        .dispatch_events()
        .iter()
        .position(|event| {
            matches!(
                event,
                Mc2DispatchEvent::DynamicArena {
                    source_slot,
                    kind: ArenaObjectKind::CastleDefender,
                    ..
                } if *source_slot == defender_slot
            )
        })
        .expect("ordinary Castle defender dispatch");
    assert!(castle_dispatch_index < defender_dispatch_index);

    session.reset();
    session.select_campaign_entry_stage();
    let positive_house_slots = session
        .session
        .baseline
        .arena
        .objects
        .owner_mana_rows
        .iter()
        .filter(|row| row.source_class == HOUSE_CLASS && row.source_model == HOUSE_MODEL)
        .filter(|row| row.mana > 0)
        .map(|row| row.source_entity_index)
        .collect::<BTreeSet<_>>();
    let disabled_house = session
        .ordinary()
        .houses()
        .iter()
        .copied()
        .find(|house| house.active && positive_house_slots.contains(&house.entity_index))
        .expect("qualified positive-mana House for disable path");
    let disabled_mana = session
        .session
        .baseline
        .arena
        .objects
        .owner_mana_rows
        .iter()
        .find(|row| row.source_entity_index == disabled_house.entity_index)
        .expect("disabled House owner row")
        .mana;
    let baseline_global = session.world_objects().owner_mana_global();
    let baseline_positive_rows = session.world_objects().owner_mana_rows.iter()
        .filter(|row| row.active && row.mana > 0)
        .map(|row| {
            (row.source_entity_index,
                (row.source_class, row.source_model, row.player_entity_index, row.mana))
        })
        .collect::<BTreeMap<_, _>>();
    let baseline_campaign_hash = session.campaign_state_hash();
    session
        .fixture_ordinary_mut()
        .inject_house_damage(
            disabled_house.entity_index,
            disabled_house.life.wrapping_add(1),
            111,
        )
        .expect("qualified House destruction mailbox");
    session.step_outer_turn(PlayerCommand::default(), 0);
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert!(session.dispatch_events().iter().any(|event| {
        matches!(
            event,
            Mc2DispatchEvent::House { events, .. }
                if events.iter().any(|event| matches!(
                    event,
                    HouseStepEvent::RemoveFootprint { entity_index, .. }
                        if *entity_index == disabled_house.entity_index
                ))
        )
    }));
    assert!(
        !session
            .ordinary()
            .houses()
            .iter()
            .find(|house| house.entity_index == disabled_house.entity_index)
            .expect("disabled House state")
            .active
    );
    assert_eq!(
        session
            .world_objects()
            .owner_class
            .get(&disabled_house.entity_index),
        Some(&HOUSE_CLASS)
    );
    assert!(
        session
            .world_objects()
            .map_chains()
            .is_linked(disabled_house.entity_index)
    );
    let disabled_raw =
        &session.session.state.live.arena.entities[usize::from(disabled_house.entity_index)];
    assert!(disabled_raw.active);
    assert_eq!(disabled_raw.class, HOUSE_CLASS);
    assert!(disabled_raw.drawing_disabled());
    // RemoveCastleStage creates an Archer for the remaining occupants.
    // AddArchers sets mana to half its 1,000 max life; this new class-5
    // entity enters sub_60F00 on the next boundary, not its birth pass.
    let newborns = session.world_objects().authored_class5().iter()
        .filter(|row| row.active && row.model == 4
            && !baseline_positive_rows.contains_key(&row.source_entity_index))
        .collect::<Vec<_>>();
    assert_eq!(newborns.len(), 1, "demolition produces one new Archer");
    let newborn = newborns[0];
    let newborn_slot = newborn.source_entity_index;
    let newborn_generation = session.world_objects().slot_generation(newborn_slot);
    assert_eq!(newborn.mana, 500);
    assert_eq!(session.world_objects().source_owner(newborn_slot), 0);
    assert_eq!(
        session.world_objects().owner_mana_global(), baseline_global,
        "the birth pass retains its pre-demolition census"
    );
    session.step_outer_turn(PlayerCommand::default(), 0);
    assert_eq!(
        session.world_objects().source_owner(disabled_house.entity_index),
        0
    );
    assert!(
        !session
            .world_objects()
            .owner_class
            .contains_key(&disabled_house.entity_index)
    );
    assert!(
        !session
            .world_objects()
            .map_chains()
            .is_linked(disabled_house.entity_index)
    );
    assert!(
        !session
            .world_objects()
            .owner_mana_rows
            .iter()
            .any(|row| row.source_entity_index == disabled_house.entity_index)
    );
    assert_eq!(session.world_objects().slot_generation(newborn_slot), newborn_generation);
    let newborn_rows = session.world_objects().owner_mana_rows.iter()
        .filter(|row| row.source_entity_index == newborn_slot)
        .collect::<Vec<_>>();
    assert_eq!(newborn_rows.len(), 1, "the newborn is counted exactly once");
    assert_eq!(
        (newborn_rows[0].source_class, newborn_rows[0].source_model,
            newborn_rows[0].player_entity_index, newborn_rows[0].mana),
        (5, 4, 0, 500)
    );
    let mut expected_positive_rows = baseline_positive_rows;
    assert!(expected_positive_rows.remove(&disabled_house.entity_index).is_some());
    assert!(expected_positive_rows.insert(newborn_slot, (5, 4, 0, 500)).is_none());
    let current_positive_rows = session.world_objects().owner_mana_rows.iter()
        .filter(|row| row.active && row.mana > 0)
        .map(|row| {
            (row.source_entity_index,
                (row.source_class, row.source_model, row.player_entity_index, row.mana))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        current_positive_rows.len(), expected_positive_rows.len(),
        "no positive-mana source is duplicated"
    );
    assert_eq!(
        current_positive_rows.into_iter().collect::<BTreeMap<_, _>>(), expected_positive_rows,
        "the House removal and actual Archer birth are the only positive-mana changes"
    );
    assert_eq!(
        session.world_objects().owner_mana_global(),
        baseline_global - disabled_mana + 500,
        "house={} disabled_mana={} baseline={} current rows={:?} events={:?}",
        disabled_house.entity_index,
        disabled_mana,
        baseline_global,
        session.world_objects().owner_mana_rows,
        session.world_objects().events()
    );
    assert_ne!(session.campaign_state_hash(), baseline_campaign_hash);
    session.reset();
    assert_eq!(session.campaign_state_hash(), baseline_campaign_hash);
    assert_eq!(session.world_objects().owner_mana_global(), baseline_global);
    assert!(
        session
            .world_objects()
            .owner_mana_rows
            .iter()
            .any(|row| row.source_entity_index == disabled_house.entity_index)
    );
}
