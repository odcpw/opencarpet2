use super::*;
use crate::campaign::backend::Mc2CampaignInputs;
use crate::game_session::GameCommand;
use crate::game_definition::SemanticLevelId;
use crate::game_runtime::CampaignMenuCommand;
use crate::level_definition::SpellKind;
use std::path::PathBuf;

fn installed_resolver() -> Mc2RuntimePackageResolver {
    let resources = crate::campaign::test_fixtures::campaign_resource_pairs(
        Some("MC_SECRET_RETURN_RESOURCES"),
    );
    Mc2RuntimePackageResolver::load(
        resources
            .iter()
            .map(|row| Mc2CampaignInputs::with_owner_cache(&row["package"], &row["owner"])),
    )
    .unwrap()
}

// This is the same qualified Level 3 spell-carry entry used by
// `runtime_replay_save_retains_entry_carry_after_level_three_spell_selection_and_pause`.
fn carried_entry_resolver() -> Mc2RuntimePackageResolver {
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let level_one = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| generated.join("mc-bhq8-level1-collision-v5-night"));
    Mc2RuntimePackageResolver::load([
        Mc2CampaignInputs::new(level_one),
        Mc2CampaignInputs::new(generated.join("level2-day-block32-campaign-v2")),
        Mc2CampaignInputs::new(generated.join("level3-day-block32-campaign-recipe-v2")),
    ]).unwrap()
}

#[test]
fn world_snapshot_preserves_carried_entry_and_future_reset() {
    let resolver = carried_entry_resolver();
    let mut source = GameRuntime::<Mc2CampaignBackend>::title(12_101).unwrap();
    let guard = source.identity().guard();
    let loading = resolver.new_game(&mut source, guard).unwrap();
    let map = resolver.show_new_game_map(&mut source, loading.guard()).unwrap();
    let map = resolver.campaign_menu_command(&mut source, map.guard(), CampaignMenuCommand::UnlockAllMissions).unwrap();
    let map = resolver.campaign_menu_command(&mut source, map.guard(), CampaignMenuCommand::SelectMission {
        level_id: SemanticLevelId::parse("level.magic_carpet_2.revealed_way").unwrap(),
    }).unwrap();
    let loading = resolver.campaign_menu_command(&mut source, map.guard(), CampaignMenuCommand::StartMission).unwrap();
    resolver
        .open_pending(&mut source, loading.guard(), 12_101)
        .unwrap();
    let source_session = source.session_mut().unwrap();
    source_session
        .backend_mut()
        .install_semantic_spell_carry_for_test(
            vec![SpellKind::Fireball, SpellKind::Castle],
            Some(SpellKind::Fireball),
        )
        .unwrap();
    let carried = source_session
        .backend()
        .semantic_spell_state_for_test()
        .unwrap();
    assert_eq!(
        carried,
        (
            vec![SpellKind::Fireball, SpellKind::Castle],
            Some(SpellKind::Fireball)
        )
    );
    for _ in 0..3 {
        source_session
            .advance(source_session.identity().guard(), GameCommand::default())
            .unwrap();
    }
    let before = source.session().unwrap().snapshot().value;
    assert_eq!(source.session().unwrap().backend().campaign.generation(), 0);
    let bytes = resolver.save_game_state(&source).unwrap();
    let mut restored = GameRuntime::<Mc2CampaignBackend>::title(12_102).unwrap();
    let guard = restored.identity().guard();
    resolver
        .load_world_state(&mut restored, guard, 12_102, &bytes, None)
        .unwrap();
    assert_eq!(restored.session().unwrap().snapshot().value, before);
    assert_eq!(restored.session().unwrap().identity().generation, 1);
    assert_eq!(restored.session().unwrap().backend().campaign.generation(), 0,
        "campaign entry generation is independent of the neutral guard");
    assert_eq!(
        restored
            .session()
            .unwrap()
            .backend()
            .semantic_spell_state_for_test()
            .unwrap(),
        carried
    );

    // The future reset uses the retained entry/carry owner, not a fresh direct
    // package entry. Compare the ordinary reset on both independent sessions.
    let source_session = source.session_mut().unwrap();
    let source_reset = source_session
        .reset(source_session.identity().guard())
        .unwrap()
        .value;
    let restored_session = restored.session_mut().unwrap();
    let restored_reset = restored_session
        .reset(restored_session.identity().guard())
        .unwrap()
        .value;
    assert_eq!(restored_reset, source_reset);
    assert_eq!(
        restored_session
            .backend()
            .semantic_spell_state_for_test()
            .unwrap(),
        carried
    );
    assert_eq!(restored_session.backend().campaign.generation(), 1);

    // A later source reset generation remains distinct from a new neutral
    // owner's lifecycle generation when the saved world is opened again.
    source_session.reset(source_session.identity().guard()).unwrap();
    restored_session.reset(restored_session.identity().guard()).unwrap();
    assert_eq!(source_session.backend().campaign.generation(), 2);
    assert_eq!(restored_session.backend().campaign.generation(), 2);
    let reset_snapshot = source_session.snapshot().value;
    let bytes_after_reset = resolver.save_game_state(&source).unwrap();
    let mut second = GameRuntime::<Mc2CampaignBackend>::title(12_105).unwrap();
    let guard = second.identity().guard();
    resolver.load_world_state(&mut second, guard, 12_105, &bytes_after_reset, None).unwrap();
    let session = second.session().unwrap();
    assert_eq!(session.identity().generation, 1);
    assert_eq!(session.backend().campaign.generation(), 2);
    assert_eq!(session.snapshot().value, reset_snapshot);
}

#[test]
fn world_snapshot_rejects_bad_receipt_without_publishing_candidate() {
    let resolver = installed_resolver();
    let mut source = GameRuntime::<Mc2CampaignBackend>::title(12_103).unwrap();
    let guard = source.identity().guard();
    let loading = resolver.new_game(&mut source, guard).unwrap();
    resolver
        .open_pending(&mut source, loading.guard(), 12_103)
        .unwrap();
    let session = source.session_mut().unwrap();
    session
        .advance(session.identity().guard(), GameCommand::default())
        .unwrap();
    let bytes = resolver.save_game_state(&source).unwrap();
    let mut world = WorldFile::decode(&bytes).unwrap();
    world.receipt.state ^= 1;
    // Re-encode a correct envelope checksum so the candidate must reach the
    // authoritative receipt check rather than stopping at transport integrity.
    let invalid = WorldFile::encode(&world).unwrap();
    let mut target = GameRuntime::<Mc2CampaignBackend>::title(12_104).unwrap();
    let before = target.identity();
    let error = resolver
        .load_world_state(&mut target, before.guard(), 12_104, &invalid, None)
        .unwrap_err();
    assert!(
        error.contains("restored world differs from the saved mission"),
        "{error}"
    );
    assert_eq!(target.identity(), before);
    assert!(target.session().is_none());
    let identity = resolver
        .load_world_state(&mut target, before.guard(), 12_104, &bytes, None)
        .unwrap();
    assert_eq!(identity.mode, RuntimeMode::Playing);
    assert_eq!(
        target.session().unwrap().snapshot().value,
        source.session().unwrap().snapshot().value
    );

    // A same-runtime load retains the receiving process settings, just like
    // the recording reader. A cold load has no detached process context.
    let session = identity.session.as_ref().unwrap().guard();
    target.toggle_player_names(identity.guard(), session).unwrap();
    let title = resolver.close_to_title(&mut target, identity.guard(), session).unwrap();
    let warm = resolver.load_game_state(&mut target, title.guard(), 12_104, &bytes, None).unwrap();
    assert_eq!(warm.mode, RuntimeMode::Playing);
    assert!(!warm.source_player_names_visible);
}
