use super::*;

#[test]
fn snapshot_journal_round_trips_retained_window_and_rejects_bad_sequence() {
    let mut journal = EffectJournal::new();
    journal.append_scene_change(7, 2);
    journal.append_scene_change(8, 3);
    let receipt = journal.receipt();
    let value = serde_json::to_value(&journal).unwrap();
    let restored: EffectJournal = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(restored, journal);
    assert_eq!(restored.receipt(), receipt);
    let mut broken = value.clone();
    broken["records"][1]["sequence"] = serde_json::json!(9);
    assert!(serde_json::from_value::<EffectJournal>(broken).is_err());
    let mut oversized = value.clone();
    oversized["records"] = serde_json::Value::Array(vec![value["records"][0].clone(); MAX_RETAINED_EFFECTS + 1]);
    assert!(serde_json::from_value::<EffectJournal>(oversized).is_err());
}
