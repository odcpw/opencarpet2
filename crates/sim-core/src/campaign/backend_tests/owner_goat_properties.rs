use super::*;

#[test]
fn published_mc2_goat_radius_and_cadence_change_only_the_selected_goats_first_target() {
    let root = level_one_descriptor_fixture_path();
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&root, &catalog).unwrap();
    let folder = temporary_workspace_path("mc2-goat-placement-properties");
    let store =
        WorkspaceStore::create(&folder, "campaign-goat-policy-authoring", base.clone()).unwrap();
    let vigilant =
        publish_enemy_goat_policy(&store, &catalog, &base, "vigilant", "vigilant_goat_v1");
    let open = |definition: &GameDefinition, handle| {
        GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition.clone()),
            handle,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap()
    };
    let mut control = open(&vigilant, 601);
    control
        .step(guard(&control), GameCommand::default())
        .unwrap();
    let step = &control.backend().campaign;
    let first_goat = step
        .simulation()
        .goats()
        .iter()
        .find(|goat| {
            goat.phase != 0
                && goat.action == 14
                && goat.target_entity_index
                    == Some(step.simulation().shared_spells().players()[0].entity_index)
        })
        .expect("a real patrol Goat perceives the player on the first vigilant visit");
    let slot = first_goat.entity_index;
    let row = vigilant.level_definition().unwrap().entities().iter().find(|entity| {
        matches!(step.definition().movable_entity_binding(entity.id()),
            Some(crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource {initial_source_slot, ..})
            if *initial_source_slot == slot)
    }).unwrap();
    let id = row.id().clone();
    let mut active = vigilant;
    let mut session = open(&active, 602);
    let publish = |key, properties, active: &GameDefinition, accepted| {
        let change = ChangeSetBuilder::new(
            "campaign-goat-policy-authoring",
            active,
            key,
            RequestedTiming::SessionReset,
        )
        .operation(sim_definition::DefinitionOperation::SetGoatProperties {
            entity: id.clone(),
            properties,
        })
        .build()
        .unwrap();
        let result = store.validate(&catalog, change.clone()).unwrap();
        assert_eq!(result.accepted, accepted, "{:?}", result.diagnostics);
        if accepted {
            store
                .apply(
                    &catalog,
                    change,
                    &result.receipt_hash,
                    PublicationFault::None,
                )
                .unwrap();
        }
        store.active_definition().unwrap()
    };
    use sim_definition::authored_world::AuthoredGoatProperties;
    for (key, radius, cadence, engages) in [
        ("near", 1, 1, false),
        ("infrequent", u16::MAX, 256, false),
        ("distant", u16::MAX, 1, true),
    ] {
        active = publish(
            key,
            AuthoredGoatProperties {
                perception_radius: Some(radius),
                decision_cadence: Some(cadence),
                ..Default::default()
            },
            &active,
            true,
        );
        session
            .reopen(guard(&session), Arc::new(active.clone()))
            .unwrap();
        let initial = session.snapshot().value;
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        let sim = session.backend().campaign.simulation();
        let selected = sim.goats().iter().find(|g| g.entity_index == slot).unwrap();
        assert_eq!(selected.target_entity_index.is_some(), engages);
        assert_eq!(
            sim.source_global_rng(),
            step.simulation().source_global_rng()
        );
        for other in step
            .simulation()
            .goats()
            .iter()
            .filter(|g| g.entity_index != slot)
        {
            let actual = sim
                .goats()
                .iter()
                .find(|g| g.entity_index == other.entity_index)
                .unwrap();
            assert_eq!(
                (actual.action, actual.target_entity_index),
                (other.action, other.target_entity_index)
            );
        }
        let reached = session.snapshot().value;
        session.reset(guard(&session)).unwrap();
        assert_eq!(session.snapshot().value, initial);
        session
            .step(guard(&session), GameCommand::default())
            .unwrap();
        assert_eq!(session.snapshot().value, reached);
    }
    let invalid = publish(
        "invalid-cadence",
        AuthoredGoatProperties {
            decision_cadence: Some(0),
            ..Default::default()
        },
        &active,
        false,
    );
    assert_eq!(invalid.definition_hash(), active.definition_hash());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn published_mc2_goat_classes_and_placement_overrides_coexist_through_reopen() {
    use sim_definition::{
        DefinitionOperation, authored_class::AuthoredCreatureClass,
        authored_world::AuthoredGoatProperties,
    };
    let root = level_one_descriptor_fixture_path();
    let catalog = default_catalog().unwrap();
    let base = load_mc2_campaign(&root, &catalog).unwrap();
    let folder = temporary_workspace_path("owner-goat-class-precedence");
    let store = WorkspaceStore::create(&folder, "campaign-goat-policy-authoring", base.clone()).unwrap();
    let vigilant =
        publish_enemy_goat_policy(&store, &catalog, &base, "vigilant", "vigilant_goat_v1");
    let open = |definition: &GameDefinition| {
        GameSession::open(
            &Mc2CampaignAdapter,
            Arc::new(definition.clone()),
            609,
            Mc2CampaignInputs::new(&root),
        )
        .unwrap()
    };
    let mut control = open(&vigilant);
    control
        .step(guard(&control), GameCommand::default())
        .unwrap();
    let campaign = &control.backend().campaign;
    let sim = campaign.simulation();
    let player = sim.shared_spells().players()[0].entity_index;
    let placements: Vec<_> = sim.goats().iter().filter(|g| g.target_entity_index == Some(player))
        .filter_map(|g| {
            let row = vigilant.level_definition()?.entities().iter().find(|row| matches!(
                campaign.definition().movable_entity_binding(row.id()),
                Some(crate::campaign::spec::Mc2EntityRuntimeBinding::InitialSource { initial_source_slot, .. })
                if *initial_source_slot == g.entity_index
            ))?;
            Some((row.id().clone(), g.entity_index))
        }).take(2).collect();
    let [(goat_a, slot_a), (goat_b, slot_b)] = placements.as_slice() else {
        panic!("two visible imported Goats must independently perceive the same player");
    };
    let class_a = SemanticId::parse("creature_class.farsighted").unwrap();
    let class_b = SemanticId::parse("creature_class.nearsighted").unwrap();
    let class = |radius, life| AuthoredCreatureClass::Goat {
        properties: AuthoredGoatProperties {
            speed: Some(61),
            perception_radius: Some(radius),
            decision_cadence: Some(1),
            max_life: Some(life),
            ..Default::default()
        },
        sprite: None,
    };
    let publish = |active: &GameDefinition, key, operations: Vec<DefinitionOperation>| {
        let mut change = ChangeSetBuilder::new(
            "campaign-goat-policy-authoring",
            active,
            key,
            RequestedTiming::SessionReset,
        );
        for operation in operations {
            change = change.operation(operation);
        }
        let change = change.build().unwrap();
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
        store.active_definition().unwrap()
    };
    let assigned = publish(
        &vigilant,
        "assign",
        vec![
            DefinitionOperation::PutCreatureClass {
                id: class_a.clone(),
                class: class(u16::MAX, 540),
            },
            DefinitionOperation::PutCreatureClass {
                id: class_b.clone(),
                class: class(1, 1350),
            },
            DefinitionOperation::AssignCreatureClass {
                entity: goat_a.clone(),
                class: Some(class_a.clone()),
            },
            DefinitionOperation::AssignCreatureClass {
                entity: goat_b.clone(),
                class: Some(class_b.clone()),
            },
        ],
    );
    let check = |session: &mut GameSession<Mc2CampaignBackend>, a_life, b_life, a_sees, b_sees| {
        session
            .step(guard(session), GameCommand::default())
            .unwrap();
        for (slot, life, sees) in [(*slot_a, a_life, a_sees), (*slot_b, b_life, b_sees)] {
            let goat = session
                .backend()
                .campaign
                .simulation()
                .goats()
                .iter()
                .find(|g| g.entity_index == slot)
                .unwrap();
            assert_eq!(goat.life, life);
            assert_eq!(goat.target_entity_index == Some(player), sees);
        }
        session.snapshot().value
    };
    let mut session = open(&assigned);
    for slot in [*slot_a, *slot_b] {
        let sim = session.backend().campaign.simulation();
        let goat = sim.goats().iter().find(|goat| goat.entity_index == slot).unwrap();
        let raw = &sim.entities()[usize::from(slot)];
        assert_eq!((goat.actual_speed, goat.minimum_speed, goat.maximum_speed), (61, 61, 61));
        assert_eq!((raw.actual_speed, raw.minimum_speed()), (61, 61));
        assert_eq!(i16::from_le_bytes([raw.record_bytes()[138], raw.record_bytes()[139]]), 61);
    }
    let first = check(&mut session, 540, 1350, true, false);
    session.reset(guard(&session)).unwrap();
    assert_eq!(first, check(&mut session, 540, 1350, true, false));
    let overridden = publish(
        &assigned,
        "override",
        vec![DefinitionOperation::SetGoatProperties {
            entity: goat_b.clone(),
            properties: AuthoredGoatProperties {
                speed: Some(83),
                perception_radius: Some(u16::MAX),
                max_life: Some(1900),
                ..Default::default()
            },
        }],
    );
    let updated = publish(
        &overridden,
        "revise",
        vec![
            DefinitionOperation::PutCreatureClass {
                id: class_b,
                class: class(1, 700),
            },
            DefinitionOperation::PutCreatureClass {
                id: class_a,
                class: class(1, 880),
            },
        ],
    );
    session
        .reopen(guard(&session), Arc::new(updated.clone()))
        .unwrap();
    let sim = session.backend().campaign.simulation();
    let goat = sim.goats().iter().find(|goat| goat.entity_index == *slot_b).unwrap();
    let raw = &sim.entities()[usize::from(*slot_b)];
    assert_eq!((goat.actual_speed, goat.minimum_speed, goat.maximum_speed), (83, 83, 83));
    assert_eq!((raw.actual_speed, raw.minimum_speed()), (83, 83));
    let reached = check(&mut session, 880, 1900, false, true);
    assert_eq!(reached, check(&mut open(&updated), 880, 1900, false, true));
    std::fs::remove_dir_all(folder).unwrap();
}
