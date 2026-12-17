use super::*;
use crate::game_runtime::{GameRuntime, RuntimeMode, RuntimeTransitionError};
use crate::game_session::GameCommand;
use std::{fs, path::PathBuf};

fn installed_resolver() -> Mc2RuntimePackageResolver {
    let resources = crate::campaign::test_fixtures::campaign_resource_pairs(Some("MC_SECRET_RETURN_RESOURCES"));
    Mc2RuntimePackageResolver::load(resources.iter().map(|row|
        Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"]))).unwrap()
}

#[test]
fn unmarked_current_switch_history_prefers_corrected_policy() {
    let resolver = installed_resolver();
    let mut source = GameRuntime::<Mc2CampaignBackend>::title(10_201).unwrap();
    let title = source.identity();
    let loading = resolver.new_game(&mut source, title.guard()).unwrap();
    resolver.open_pending(&mut source, loading.guard(), 10_201).unwrap();
    let session = source.session_mut().unwrap();
    session.step(session.identity().guard(), GameCommand::default()).unwrap();
    let snapshot = source.session().unwrap().snapshot().value;
    let mut save: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&source).unwrap()).unwrap();
    assert_eq!(save.switch_occupancy_start_operation, Some(0));
    save.switch_occupancy_start_operation = None;
    save.receipt_sha256 = save.compute_receipt_sha256();
    assert!(save.verify());

    let unmarked = serde_json::to_vec(&save).unwrap();
    let mut cold = GameRuntime::<Mc2CampaignBackend>::title(10_202).unwrap();
    let title = cold.identity();
    resolver.load_replay(&mut cold, title.guard(), 10_202, &unmarked).unwrap();
    assert_eq!(cold.session().unwrap().snapshot().value, snapshot);
    assert!(!cold.session().unwrap().backend().campaign.simulation().replay_legacy_switch_occupancy_for_test());
    let promoted: Mc2CampaignReplaySave = serde_json::from_slice(&resolver.save_replay(&cold).unwrap()).unwrap();
    assert_eq!(promoted.switch_occupancy_start_operation, None,
        "an unmarked current replay must choose the corrected policy first");
    assert_eq!(resolver.save_replay(&cold).unwrap(), unmarked,
        "a verified unmarked current history needs no extra header");
}

#[test]
#[ignore = "requires the retained Nov 28 original flight and all installed owner packages"]
fn retained_area_exit_history_restores_and_new_operations_use_current_owners() {
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let path = std::env::var_os("MC_HISTORIC_SWITCH_REPLAY").map(PathBuf::from)
        .unwrap_or_else(|| generated.join("three-campaign-playtest/fresh-campaign/campaign.mcs"));
    let bytes = fs::read(&path).expect("retained original pre-switch-fix flight");
    let original: Mc2CampaignReplaySave = serde_json::from_slice(&bytes).unwrap();
    assert!(original.verify());
    assert_eq!(original.switch_occupancy_start_operation, None);
    assert_eq!(original.expected_tick, 11_365);
    let boundary = original.operations.len();
    let resolver = installed_resolver();
    let mut restored = GameRuntime::<Mc2CampaignBackend>::title(10_203).unwrap();
    let title = restored.identity();
    let identity = resolver.load_replay(&mut restored, title.guard(), 10_203, &bytes).unwrap();
    assert_eq!(identity.mode, RuntimeMode::Paused);
    assert_eq!(identity.session.as_ref().unwrap().tick, original.expected_tick);
    let session = restored.session().unwrap();
    assert_eq!(session.backend().switch_occupancy_start_operation, Some(boundary));
    assert!(!session.backend().campaign.simulation().replay_legacy_switch_occupancy_for_test(),
        "verified historical operations must end with current ownership enabled");
    let snapshot = session.backend().snapshot();
    assert_eq!((snapshot.state_hash, snapshot.terrain_hash, snapshot.effect_head, &snapshot.effect_journal_sha256),
        (original.expected_state_hash, original.expected_terrain_hash, original.expected_effect_head, &original.expected_effect_journal_sha256));
    let promoted_bytes = resolver.save_replay(&restored).unwrap();
    let promoted: Mc2CampaignReplaySave = serde_json::from_slice(&promoted_bytes).unwrap();
    assert_eq!(promoted.switch_occupancy_start_operation, Some(boundary));
    assert_eq!(promoted.operations, original.operations);

    let mut bad = promoted.clone();
    bad.switch_occupancy_start_operation = Some(boundary + 1);
    bad.receipt_sha256 = bad.compute_receipt_sha256();
    let invalid = serde_json::to_vec(&bad).unwrap();
    let before_identity = restored.identity();
    let before_snapshot = restored.session().unwrap().snapshot();
    assert!(matches!(resolver.load_replay(&mut restored, before_identity.guard(), 10_203, &invalid),
        Err(Mc2CampaignReplaySaveError::Runtime(RuntimeTransitionError::InvalidMode {
            expected: RuntimeMode::Title, actual: RuntimeMode::Paused,
        }))));
    assert_eq!(restored.identity(), before_identity);
    assert_eq!(restored.session().unwrap().snapshot(), before_snapshot);
    assert_eq!(resolver.save_replay(&restored).unwrap(), promoted_bytes);
    let mut rejected = GameRuntime::<Mc2CampaignBackend>::title(10_204).unwrap();
    let rejected_title = rejected.identity();
    assert!(matches!(resolver.load_replay(&mut rejected, rejected_title.guard(), 10_204, &invalid),
        Err(Mc2CampaignReplaySaveError::InvalidSave { message })
            if message == "source switch occupancy has an invalid replay boundary"));
    assert_eq!(rejected.identity(), rejected_title);
    assert!(rejected.session().is_none());

    let playing = restored.resume(before_identity.guard()).unwrap();
    let session = restored.session_mut().unwrap();
    let next = session.step(session.identity().guard(), GameCommand::default()).unwrap();
    assert_eq!(next.identity.tick, original.expected_tick + 1);
    assert_eq!(playing.mode, RuntimeMode::Playing);
    assert!(!session.backend().campaign.simulation().replay_legacy_switch_occupancy_for_test());
    let continued_snapshot = session.snapshot().value;
    let continued = resolver.save_replay(&restored).unwrap();
    let packet: Mc2CampaignReplaySave = serde_json::from_slice(&continued).unwrap();
    assert_eq!(packet.switch_occupancy_start_operation, Some(boundary));
    assert!(packet.operations.len() > boundary);
    let mut cold = GameRuntime::<Mc2CampaignBackend>::title(10_205).unwrap();
    let title = cold.identity();
    resolver.load_replay(&mut cold, title.guard(), 10_205, &continued).unwrap();
    assert_eq!(cold.session().unwrap().snapshot().value, continued_snapshot);
    assert!(!cold.session().unwrap().backend().campaign.simulation().replay_legacy_switch_occupancy_for_test());
    assert_eq!(fs::read(path).unwrap(), bytes, "the original capture is unchanged");
}
