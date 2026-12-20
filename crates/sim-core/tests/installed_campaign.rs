//! Opt-in integration check against the offline installer's private mission tree.
use sim_core::{
    PlayerCommand,
    campaign::{CampaignSession, spec::CampaignSelection},
    native_world::Mc2DispatchEvent,
};
use std::path::PathBuf;

#[test]
#[ignore = "set MC2_TEST_CAMPAIGN to the installed campaign directory"]
fn open_and_step_every_mission() {
    let root = PathBuf::from(std::env::var_os("MC2_TEST_CAMPAIGN").expect("campaign directory"));
    let catalog = include_str!("../src/campaign/backend/runtime_catalog.tsv");
    let mut visited = std::collections::BTreeSet::new();
    let mut failures = Vec::new();
    for line in catalog.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = line.split('\t');
        let internal = fields.next().unwrap().parse::<u16>().unwrap();
        let id = fields.next().unwrap();
        assert!(visited.insert(internal), "duplicate mission {id}");
        let selection = CampaignSelection::ordinary(internal + 1)
            .or_else(|| CampaignSelection::secret_destination(internal))
            .expect("ordinary or secret mission");
        let path = root.join(id);
        eprintln!("Opening {id}");
        let mut session = match CampaignSession::open_with_owner_cache(
            path.join("package"),
            path.join("environment"),
            selection,
        ) {
            Ok(session) => session,
            Err(error) => {
                failures.push(format!("{id} failed to open ({error})"));
                continue;
            }
        };
        let start = session.tick();
        for _ in 0..4 {
            session.step(PlayerCommand::default(), 0);
            if let Some(error) = session
                .simulation()
                .dispatch_events()
                .iter()
                .find(|event| matches!(event, Mc2DispatchEvent::Error { .. }))
            {
                failures.push(format!("{id} failed to advance ({error:?})"));
                break;
            }
        }
        if session.tick() <= start {
            failures.push(format!("{id} stalled"));
        }
    }
    assert_eq!(visited.len(), 30);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
