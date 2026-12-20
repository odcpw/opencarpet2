use crate::campaign::source_player_result::SourcePlayerResult;
use crate::spells::castle::source::CastleBuildFootprint;

#[test]
fn snapshot_player_header_rejects_out_of_range_slot() {
    let state = SourcePlayerResult::source_level_start(7);
    let mut stored = serde_json::to_value(state).unwrap();
    assert_eq!(serde_json::from_value::<SourcePlayerResult>(stored.clone()).unwrap(), state);
    stored["source_player_slot"] = serde_json::json!(8);
    assert!(serde_json::from_value::<SourcePlayerResult>(stored).is_err());
}

#[test]
fn build_footprint_snapshot_rejects_mismatched_dimensions() {
    let original = CastleBuildFootprint::from_owner_cells(1, 2, 1, &[3, 4, 5, 6]).unwrap();
    let mut stored = serde_json::to_value(&original).unwrap();
    assert_eq!(serde_json::from_value::<CastleBuildFootprint>(stored.clone()).unwrap(), original);
    stored["width"] = serde_json::json!(3);
    assert!(serde_json::from_value::<CastleBuildFootprint>(stored).is_err());
}
