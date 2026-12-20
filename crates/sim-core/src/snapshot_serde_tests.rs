use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Record {
    #[serde(with = "super::array")]
    bytes: [u8; 40],
}

#[test]
fn fixed_records_round_trip_and_reject_incorrect_lengths() {
    let original = Record { bytes: [7; 40] };
    let encoded = serde_json::to_vec(&original).unwrap();
    assert_eq!(
        serde_json::from_slice::<Record>(&encoded).unwrap(),
        original
    );
    for length in [39, 41] {
        let bad = serde_json::json!({"bytes": vec![7; length]});
        assert!(serde_json::from_value::<Record>(bad).is_err());
    }
}
