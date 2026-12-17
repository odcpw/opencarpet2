use super::*;
use sim_definition::{
    DefinitionOperation, authored_class::AuthoredCreatureClass,
    authored_world::AuthoredBeeProperties,
};

#[test]
fn imported_bee_class_overrides_constructor_fields_but_retains_captured_state() {
    use crate::campaign::spec::Mc2EntityRuntimeBinding;
    use crate::native_world::creatures::bee::mc2::adopt_imported_bees_with_policy;

    let package = std::env::var_os("MC_LEVEL5_PACKAGE").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../private/generated/dragon-bee-20261105-integration/level5-owner-current/level5"),
        PathBuf::from,
    );
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&package, &catalog).unwrap();
    let mut session = GameSession::open(
        &Mc2CampaignAdapter, Arc::new(base.clone()), 83, Mc2CampaignInputs::new(&package),
    ).unwrap();
    let campaign = &session.backend().campaign;
    let id = base.level_definition().unwrap().entities().iter().find(|entity| matches!(
        campaign.definition().movable_entity_binding(entity.id()),
        Some(Mc2EntityRuntimeBinding::InitialSource { initial_source_slot: 136, .. })
    )).expect("original Level 5 Bee has a semantic binding").id().clone();
    let directory = temporary_workspace_path("initial-bee-class");
    let store = WorkspaceStore::create(&directory, "initial-bee-class", base.clone()).unwrap();
    let class = SemanticId::parse("creature_class.initial_bee").unwrap();
    let authored = AuthoredBeeProperties {
        initial_mana: Some(900), minimum_speed: Some(41), initial_speed: Some(73),
        attack_damage: Some(77), scan_period: Some(7), descent: Some(-19),
        collision_half_width: Some(333), collision_vertical_offset: Some(44),
        ..Default::default()
    };
    let change = ChangeSetBuilder::new("initial-bee-class", &base, "custom", RequestedTiming::SessionReset)
        .operation(DefinitionOperation::PutCreatureClass {
            id: class.clone(), class: AuthoredCreatureClass::Bee { properties: authored, sprite: None },
        })
        .operation(DefinitionOperation::AssignCreatureClass { entity: id, class: Some(class) })
        .build().unwrap();
    let checked = store.validate(&catalog, change.clone()).unwrap();
    assert!(checked.accepted, "{:?}", checked.diagnostics);
    store.apply(&catalog, change, &checked.receipt_hash, PublicationFault::None).unwrap();
    session.reopen(guard(&session), Arc::new(store.active_definition().unwrap())).unwrap();

    let sim = session.backend_mut().campaign.simulation_mut();
    let row = sim.entities()[136].clone();
    let sibling = sim.entities()[137].clone();
    assert_eq!((row.minimum_speed(), row.actual_speed, row.subspell_index), (41, 73, 77));
    assert_eq!((row.array_pitch(), row.array_yaw()), (333, 44));
    assert_eq!(row.mana, (i64::from(row.max_life) * 900 / 3000) as i32);
    let definition = sim.session.definition.clone();
    let handle = sim.source_arena().handle(136).unwrap();
    adopt_imported_bees_with_policy(sim.source_arena_mut(), |handle| definition.initial_bee_policy(handle));
    let bee = sim.world_objects().bee_creatures().iter()
        .find(|bee| bee.source_entity_index == 136).unwrap();
    assert_eq!((bee.minimum_speed, bee.actual_speed, bee.subspell_index), (41, 73, 77));
    assert_eq!((bee.action_window, bee.vertical_step, bee.shift_rot_x, bee.collision_vertical_offset), (7, -19, 333, 44));
    assert_eq!(bee.mana, (i64::from(row.max_life) * 900 / i64::from(bee.properties.max_life)) as i32);
    assert_eq!(bee.maximum_speed, i16::from_le_bytes([row.record_bytes()[138], row.record_bytes()[139]]));
    assert_eq!(bee.shift_rot_y, row.array_fov() as u16);
    assert_eq!((bee.life, bee.position, bee.entity_rng, bee.action, bee.phase),
               (row.life, row.position, row.entity_rng, row.action, row.phase));
    assert_eq!(sim.source_arena().handle(136), Some(handle));
    let other = sim.world_objects().bee_creatures().iter()
        .find(|bee| bee.source_entity_index == 137).unwrap();
    assert_eq!((other.mana, other.actual_speed, other.entity_rng, other.position),
               (sibling.mana, sibling.actual_speed, sibling.entity_rng, sibling.position));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn group_born_bee_class_initializes_the_same_explicit_fields() {
    let package = descriptor_fixture_path();
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&package, &catalog).unwrap();
    let directory = temporary_workspace_path("group-bee-constructor");
    let store = WorkspaceStore::create(&directory, "group-bee-constructor", base.clone()).unwrap();
    let bee = sim_definition::adapter::stable_entity_id("creature.bee.at_97_17").unwrap();
    let class = SemanticId::parse("creature_class.group_bee").unwrap();
    let change = ChangeSetBuilder::new("group-bee-constructor", &base, "custom", RequestedTiming::SessionReset)
        .operation(DefinitionOperation::PutCreatureClass {
            id: class.clone(), class: AuthoredCreatureClass::Bee {
                properties: AuthoredBeeProperties {
                    max_life: Some(950), initial_mana: Some(900), minimum_speed: Some(41), initial_speed: Some(73),
                    attack_damage: Some(77), scan_period: Some(7), descent: Some(-19),
                    collision_half_width: Some(333), collision_vertical_offset: Some(44),
                    ..Default::default()
                }, sprite: None,
            },
        })
        .operation(DefinitionOperation::AssignCreatureClass { entity: bee, class: Some(class) })
        .build().unwrap();
    let checked = store.validate(&catalog, change.clone()).unwrap();
    assert!(checked.accepted, "{:?}", checked.diagnostics);
    store.apply(&catalog, change, &checked.receipt_hash, PublicationFault::None).unwrap();
    let mut session = GameSession::open(
        &Mc2CampaignAdapter, Arc::new(store.active_definition().unwrap()), 84,
        Mc2CampaignInputs::new(&package),
    ).unwrap();
    let sim = session.backend_mut().campaign.simulation_mut();
    sim.activate_authored_group_prerequisite_for_test(21).unwrap();
    let bee = sim.world_objects().bee_creatures().iter()
        .find(|source| source.authored_index() == Some(229)).expect("group 21 Bee is born");
    assert_eq!((bee.minimum_speed, bee.actual_speed, bee.subspell_index), (41, 73, 77));
    assert_eq!((bee.action_window, bee.vertical_step, bee.shift_rot_x, bee.collision_vertical_offset), (7, -19, 333, 44));
    assert_eq!(bee.mana, (i64::from(bee.max_life) * 900 / i64::from(bee.properties.max_life)) as i32);
    assert_eq!((bee.max_life, bee.mana), (950, 900));
    assert_eq!(bee.source_byte_39, 7 - i16::from(bee.source_byte_3e % 7) + 4);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn group_born_bee_flies_at_its_published_clearance_after_reset() {
    let package = descriptor_fixture_path();
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&package, &catalog).unwrap();
    let directory = temporary_workspace_path("group-bee-class");
    let store = WorkspaceStore::create(&directory, "group-bee-class", base.clone()).unwrap();
    let bee = sim_definition::adapter::stable_entity_id("creature.bee.at_97_17").unwrap();
    let class = SemanticId::parse("creature_class.high_flyer").unwrap();
    let change = ChangeSetBuilder::new(
        "group-bee-class",
        &base,
        "high-flight",
        RequestedTiming::SessionReset,
    )
    .operation(DefinitionOperation::PutCreatureClass {
        id: class.clone(),
        class: AuthoredCreatureClass::Bee {
            properties: AuthoredBeeProperties {
                ground_clearance: Some(1200),
                max_life: Some(950),
                ..Default::default()
            },
            sprite: None,
        },
    })
    .operation(DefinitionOperation::AssignCreatureClass {
        entity: bee,
        class: Some(class),
    })
    .build()
    .unwrap();
    let checked = store.validate(&catalog, change.clone()).unwrap();
    assert!(checked.accepted, "{:?}", checked.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &checked.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
    let active = store.active_definition().unwrap();
    let fly = |session: &mut GameSession<Mc2CampaignBackend>| {
        session
            .backend_mut()
            .campaign
            .simulation_mut()
            .activate_authored_group_prerequisite_for_test(21)
            .unwrap();
        for _ in 0..8 {
            session
                .step(guard(session), GameCommand::default())
                .unwrap();
        }
        let sim = session.backend().campaign.simulation();
        sim.world_objects()
            .bee_creatures()
            .iter()
            .filter_map(|source| {
                Some((
                    source.authored_index()?,
                    (
                        source.position.z,
                        source.life,
                        source.properties.ground_clearance,
                    ),
                ))
            })
            .collect::<BTreeMap<_, _>>()
    };
    let mut session = GameSession::open(
        &Mc2CampaignAdapter,
        Arc::new(base),
        82,
        Mc2CampaignInputs::new(&package),
    )
    .unwrap();
    let control = fly(&mut session);
    session.reopen(guard(&session), Arc::new(active)).unwrap();
    let tuned = fly(&mut session);
    assert_eq!(control[&229].1, 3000);
    assert_eq!((tuned[&229].1, tuned[&229].2), (950, 1200));
    assert!(
        tuned[&229].0 > control[&229].0 + 500,
        "actual heights {:?} {:?}",
        control,
        tuned
    );
    for sibling in [230, 231] {
        assert_eq!(control[&sibling], tuned[&sibling]);
    }
    session.reset(guard(&session)).unwrap();
    assert_eq!(tuned, fly(&mut session));
    std::fs::remove_dir_all(directory).unwrap();
}
