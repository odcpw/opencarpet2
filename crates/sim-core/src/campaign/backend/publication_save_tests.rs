use super::{Mc2RuntimePackageResolver, load_mc2_campaign};
use crate::{
    campaign::backend::{Mc2CampaignBackend, Mc2CampaignInputs},
    game_runtime::{GameRuntime, RuntimeMode},
    game_session::GameCommand,
    native_world::FireballProjectileOrigin,
};
use sim_definition::{
    ChangeSetBuilder, IntegerParameter, PublicationFault, RequestedTiming, WorkspaceStore,
    default_catalog,
};
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

struct ScratchWorkspace(PathBuf);

impl Drop for ScratchWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn publish_cost(store: &WorkspaceStore, workspace_id: &str, transaction: &str, mana_cost: i64) {
    let catalog = default_catalog().unwrap();
    let base = store.active_definition().unwrap();
    let change = ChangeSetBuilder::new(
        workspace_id,
        &base,
        transaction,
        RequestedTiming::SessionReset,
    )
    .set_integer(IntegerParameter::FireballManaCost, mana_cost)
    .build()
    .unwrap();
    let validation = store.validate(&catalog, change.clone()).unwrap();
    assert!(validation.accepted, "{:?}", validation.diagnostics);
    store
        .apply(
            &catalog,
            change,
            &validation.receipt_hash,
            PublicationFault::None,
        )
        .unwrap();
}

fn enter(resolver: &Mc2RuntimePackageResolver, id: u64) -> GameRuntime<Mc2CampaignBackend> {
    let mut runtime = GameRuntime::title(id).unwrap();
    let title = runtime.identity();
    let loading = resolver.new_game(&mut runtime, title.guard()).unwrap();
    resolver
        .open_pending(&mut runtime, loading.guard(), id)
        .unwrap();
    runtime
}

fn cast_and_check_charge(runtime: &mut GameRuntime<Mc2CampaignBackend>, expected_cost: i32) {
    let session = runtime.session_mut().unwrap();
    let guard = session.identity().guard();
    session
        .step(
            guard,
            GameCommand {
                cast_left: true,
                ..GameCommand::default()
            },
        )
        .unwrap();
    let world = session.backend().campaign.simulation();
    assert_eq!(
        world.shared_spells().player_entity().mana_regen,
        -expected_cost
    );
    assert!(
        world
            .world_objects()
            .fireball_projectiles()
            .iter()
            .any(|projectile| { projectile.origin == FireballProjectileOrigin::PlayerSpell })
    );
}

#[test]
fn campaign_save_reopens_exact_publication_after_workspace_advances() {
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let package = std::env::var_os("MC_CAMPAIGN_LEVEL1_PACKAGE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            generated.join("settlement-20261105-integration/owner-closed-v6/level1")
        });
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let scratch = ScratchWorkspace(
        generated.join(format!("publication-save-{}-{stamp}", std::process::id())),
    );
    let workspace = scratch.0.join("selected");
    let foreign_workspace = scratch.0.join("foreign");

    let base = load_mc2_campaign(&package, &default_catalog().unwrap()).unwrap();
    let source = Mc2CampaignInputs::new(&package);
    let load = |entry: Mc2CampaignInputs| {
        Mc2RuntimePackageResolver::load([
            entry,
            Mc2CampaignInputs::new(generated.join("level2-day-block32-campaign-v2")),
            Mc2CampaignInputs::new(generated.join("level3-day-block32-campaign-recipe-v2")),
        ])
        .unwrap()
    };
    let unmodified = load(source.clone());
    cast_and_check_charge(&mut enter(&unmodified, 32_101), 100);

    let store = WorkspaceStore::create(&workspace, "selected", base.clone()).unwrap();
    publish_cost(&store, "selected", "first-cost", 200);
    let configured = source.clone().with_authored_workspace(&workspace);
    let first_resolver = load(configured.clone());
    let mut live = enter(&first_resolver, 32_102);
    let first_hash = live.session().unwrap().identity().definition_hash;
    let first_revision = live.session().unwrap().identity().definition_revision;

    // Publish while the session is live, then cast with its original definition.
    publish_cost(&store, "selected", "second-cost", 250);
    cast_and_check_charge(&mut live, 200);
    let playing = live.identity();
    live.pause(playing.guard()).unwrap();
    let live_session = live.session().unwrap();
    assert_eq!(live_session.identity().definition_hash, first_hash);
    let expected = live_session.snapshot().value;
    let world = first_resolver.save_game_state(&live).unwrap();
    let replay = first_resolver.save_replay(&live).unwrap();

    let reopened = load(configured);
    let mut newer = enter(&reopened, 32_103);
    let new_session = newer.session().unwrap().identity();
    assert_eq!(new_session.definition_revision, first_revision + 1);
    assert_ne!(new_session.definition_hash, first_hash);
    cast_and_check_charge(&mut newer, 250);

    // Both formats predate the active publication seen by the reopened resolver.
    for (id, direct) in [(32_104, true), (32_105, false)] {
        let mut restored = GameRuntime::title(id).unwrap();
        let guard = restored.identity().guard();
        let identity = if direct {
            reopened
                .load_world_state(&mut restored, guard, id, &world, None)
                .unwrap()
        } else {
            reopened
                .load_replay(&mut restored, guard, id, &replay)
                .unwrap()
        };
        assert_eq!(identity.mode, RuntimeMode::Paused);
        let restored = restored.session().unwrap();
        assert_eq!(restored.identity().definition_hash, first_hash);
        assert_eq!(restored.identity().definition_revision, first_revision);
        assert_eq!(restored.snapshot().value, expected);
        assert_eq!(
            restored
                .backend()
                .campaign
                .simulation()
                .shared_spells()
                .fireball_holder()
                .mana_cost,
            200
        );
    }

    // A valid save from the same installed package and a different workspace
    // has authentic state, but its publication was never in the selected store.
    let other = WorkspaceStore::create(&foreign_workspace, "foreign", base).unwrap();
    publish_cost(&other, "foreign", "foreign-cost", 300);
    let foreign = load(source.with_authored_workspace(foreign_workspace));
    let mut source = enter(&foreign, 32_106);
    cast_and_check_charge(&mut source, 300);
    let playing = source.identity();
    source.pause(playing.guard()).unwrap();
    let foreign_save = foreign.save_game_state(&source).unwrap();
    let foreign_replay = foreign.save_replay(&source).unwrap();
    let mut receiver = GameRuntime::title(32_107).unwrap();
    let before = receiver.identity();
    assert!(
        reopened
            .load_world_state(&mut receiver, before.guard(), 32_107, &foreign_save, None)
            .is_err()
    );
    assert_eq!(receiver.identity(), before);
    assert!(
        reopened
            .load_replay(&mut receiver, before.guard(), 32_107, &foreign_replay)
            .is_err()
    );
    assert_eq!(receiver.identity(), before);
}
