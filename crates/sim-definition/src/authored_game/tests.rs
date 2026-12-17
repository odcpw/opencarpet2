use super::*;
use crate::runtime_flow::{
    RuntimeFlowDestination, RuntimeFlowEntry, RuntimeFlowNodeId, RuntimeFlowPresentationDefinition,
    RuntimeFlowPresentationEntry, SemanticGameId, SemanticPresentationCueId,
};

fn revision(byte: char) -> AuthoredGameRevision {
    let level = SemanticLevelId::parse("level.meadow").unwrap();
    let cue = |id: &str| SemanticPresentationCueId::parse(id).unwrap();
    let flow = RuntimeFlowDefinition::new(
        SemanticGameId::parse("game.meadow").unwrap(),
        level.clone(),
        level.clone(),
        vec![RuntimeFlowEntry::new(
            level.clone(),
            RuntimeFlowDestination::Title {
                node_id: RuntimeFlowNodeId::parse("flow.end").unwrap(),
            },
        )],
        RuntimeFlowPresentationDefinition::new(
            cue("presentation.title"),
            vec![RuntimeFlowPresentationEntry::new(
                level.clone(),
                cue("presentation.loading"),
                cue("presentation.entry"),
                cue("presentation.completion"),
            )],
        ),
    )
    .unwrap();
    AuthoredGameRevision::new(
        flow,
        BTreeMap::from([(level, format!("sha256:{}", byte.to_string().repeat(64)))]),
    )
    .unwrap()
}

#[test]
fn guarded_publication_retains_old_revision_and_rejects_tampering() {
    let dir = std::env::temp_dir().join(format!(
        "authored-game-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let store = AuthoredGameStore::open(dir.join("game.json"));
    let first = revision('a');
    let second = revision('b');
    assert_ne!(first.hash(), second.hash());
    store.publish(None, first.clone()).unwrap();
    assert!(store.publish(None, second.clone()).is_err());
    store.publish(Some(first.hash()), second.clone()).unwrap();
    assert!(store.publish(Some(first.hash()), first.clone()).is_err());
    let loaded = store.load().unwrap().unwrap();
    assert_eq!(loaded.active(), &second);
    assert_eq!(loaded.revision(first.hash()), Some(&first));
    let path = dir.join("game.json");
    let mut corrupt: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    corrupt["active"] = serde_json::Value::String("sha256:missing".into());
    fs::write(path, serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(store.load().is_err());
    fs::remove_dir_all(dir).unwrap();
}
