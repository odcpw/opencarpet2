use super::*;
use crate::game_runtime::GameRuntime;

/// The input is a save written by the old public native runtime from a real
/// published Level 3 Worm-health workspace, before this constructor fix.
#[test]
#[ignore = "requires MC_WORM_LEGACY_PROOF_DIR and the installed MC2 catalog"]
fn old_imported_custom_worm_receipt_retains_complete_family_after_reset() {
    let dir = PathBuf::from(std::env::var_os("MC_WORM_LEGACY_PROOF_DIR").unwrap());
    let bootstrap: Vec<serde_json::Value> = serde_json::from_slice(
        &std::fs::read(dir.parent().unwrap().join("full-mc2-bootstrap-inputs.json")).unwrap(),
    ).unwrap();
    let inputs = bootstrap.iter().enumerate().map(|(index, row)| {
        let input = Mc2CampaignInputs::with_owner_cache(
            row["package_dir"].as_str().unwrap(), row["owner_cache_path"].as_str().unwrap(),
        );
        if index == 2 { input.with_authored_workspace(dir.join("level3-workspace")) } else { input }
    }).collect::<Vec<_>>();
    let resolver = Mc2RuntimePackageResolver::load(inputs.clone()).unwrap();
    let original = std::fs::read(dir.join("level3-old-tick0.replay.json")).unwrap();
    let saved: Mc2CampaignReplaySave = serde_json::from_slice(&original).unwrap();
    assert!(saved.worm_body_health_start_operation.is_none());
    assert!(saved.operations.is_empty());

    let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(9801).unwrap();
    let title = runtime.identity();
    resolver.load_replay(&mut runtime, title.guard(), 9801, &original).unwrap();
    let family = |runtime: &GameRuntime<Mc2CampaignBackend>| {
        let rows = runtime.session().unwrap().backend().campaign.simulation().entities();
        let root = rows.iter().find(|row| row.active && row.class == 5 && row.model == 3
            && (25..=31).contains(&row.action) && row.position.x >> 8 == 150
            && row.position.y >> 8 == 19).expect("the bound imported Worm root");
        let mut family = vec![(root.max_life, root.life)];
        let mut previous = root.index;
        let mut next = u16::from_le_bytes([root.record[56], root.record[57]]);
        while next != 0 {
            assert!(family.len() <= 16, "the source body chain must terminate");
            let child = &rows[usize::from(next)];
            assert!(child.active && child.class == 5 && child.model == 3 && child.action == 232);
            assert_eq!(child.source_id, root.source_id);
            assert_eq!(u16::from_le_bytes([child.record[54], child.record[55]]), previous);
            family.push((child.max_life, child.life));
            previous = next;
            next = u16::from_le_bytes([child.record[56], child.record[57]]);
        }
        assert_eq!(family.len(), 17, "the source root has all sixteen linked bodies");
        family
    };
    let old = family(&runtime);
    assert_eq!(old[0], (18_000, 18_000));
    assert!(old[1..].iter().all(|row| *row == (18_000, 18_000)), "source-linked family: {old:?}");
    let reissued = resolver.save_replay(&runtime).unwrap();
    let mut recorded: Mc2CampaignReplaySave = serde_json::from_slice(&reissued).unwrap();
    assert!(recorded.worm_body_health_start_operation.is_none());
    assert_eq!(reissued, original, "the unaffected retained imported save roundtrips exactly");

    let mut roundtrip = GameRuntime::<Mc2CampaignBackend>::title(9802).unwrap();
    let title = roundtrip.identity();
    resolver.load_replay(&mut roundtrip, title.guard(), 9802, &reissued).unwrap();
    assert_eq!(family(&roundtrip), old);

    recorded.worm_body_health_start_operation = Some(recorded.operations.len() + 1);
    recorded.receipt_sha256 = recorded.compute_receipt_sha256();
    let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(9803).unwrap();
    let title = rejected.identity();
    assert!(resolver.load_replay(&mut rejected, title.guard(), 9803,
        &serde_json::to_vec(&recorded).unwrap()).is_err());
    assert_eq!(rejected.identity(), title);
    assert!(rejected.session().is_none());

    let session = roundtrip.session_mut().unwrap();
    session.reset(session.identity().guard()).unwrap();
    assert!(family(&roundtrip).iter().all(|row| *row == (18_000, 18_000)));
    let modern = resolver.save_replay(&roundtrip).unwrap();
    let modern: Mc2CampaignReplaySave = serde_json::from_slice(&modern).unwrap();
    assert_eq!(modern.worm_body_health_start_operation, Some(0));
    assert_eq!(modern.expected_state_hash, saved.expected_state_hash);
    assert_eq!(std::fs::read(dir.join("level3-old-tick0.replay.json")).unwrap(), original);
}

/// Observe the actual old source birth while validating the complete retained
/// public replay. The reissued file contains the verified historical boundary.
#[test]
#[ignore = "requires MC_WORM_LEGACY_PROOF_DIR and its C84 reissued Level 1 save"]
fn old_dynamic_worm_receipt_contains_actual_group_birth_and_bound_body() {
    let dir = PathBuf::from(std::env::var_os("MC_WORM_LEGACY_PROOF_DIR").unwrap());
    let bootstrap: Vec<serde_json::Value> = serde_json::from_slice(
        &std::fs::read(dir.parent().unwrap().join("full-mc2-bootstrap-inputs.json")).unwrap(),
    ).unwrap();
    let resolver = Mc2RuntimePackageResolver::load(bootstrap.iter().enumerate().map(|(index, row)| {
        let input = Mc2CampaignInputs::with_owner_cache(
            row["package_dir"].as_str().unwrap(), row["owner_cache_path"].as_str().unwrap(),
        );
        if index == 0 { input.with_authored_workspace(dir.join("level1-workspace")) } else { input }
    })).unwrap();
    let bytes = std::fs::read(dir.join("level1-c84-reissued.replay.json")).unwrap();
    let mut saved: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(saved.worm_body_health_start_operation, Some(saved.operations.len()));
    let mut runtime = GameRuntime::<Mc2CampaignBackend>::title(9804).unwrap();
    let title = runtime.identity();
    let mut group = None;
    let mut birth = None;
    resolver.load_replay_observed(&mut runtime, title.guard(), 9804, &bytes, |session| {
        let simulation = session.backend().campaign.simulation();
        for event in simulation.dispatch_events() {
            if let Mc2DispatchEvent::AuthoredGroupActivated { source_slot, group: 4, authored_indices, .. } = event {
                if authored_indices.contains(&307) {
                    group.get_or_insert((*source_slot, session.identity().tick));
                }
            }
        }
        let economy = simulation.world_objects();
        if let Some(root) = economy.authored_class5().iter().find(|row| row.authored_index == 307 && row.active) {
            let bodies = economy.authored_class5_model3_children().iter()
                .filter(|part| part.parent_entity_index == root.source_entity_index)
                .map(|part| (part.source_entity_index, part.max_life, part.life))
                .collect::<Vec<_>>();
            if bodies.len() == 16 {
                birth.get_or_insert((session.identity().tick, root.source_entity_index,
                    economy.slot_generation(root.source_entity_index), root.max_life, bodies));
            }
        }
    }).unwrap();
    let group = group.expect("the real scheduled producer activated group 4 including row307");
    let (tick, root, generation, maximum, bodies) = birth.expect("the real group constructed the complete Worm family");
    assert_eq!(maximum, 18_000);
    assert!(bodies.iter().all(|(_, maximum, _)| *maximum == 9_000), "{bodies:?}");
    eprintln!("verified old Worm group={group:?} tick={tick} root={root} generation={generation} bodies={bodies:?}");
    // The original history actually differs under the modern constructor.
    // Resealing a false policy must still fail the full replay receipt and
    // must not replace the caller's Title runtime.
    saved.worm_body_health_start_operation = Some(0);
    saved.receipt_sha256 = saved.compute_receipt_sha256();
    let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(9805).unwrap();
    let title = rejected.identity();
    assert!(resolver.load_replay(&mut rejected, title.guard(), 9805,
        &serde_json::to_vec(&saved).unwrap()).is_err());
    assert_eq!(rejected.identity(), title);
    assert!(rejected.session().is_none());
}
