use super::GoatBehaviorConfig;

#[test]
fn qualified_goat_descriptor_keeps_validation_when_class_perception_changes() {
    // Original entity-parameter row 98. Both the opening and campaign use it.
    let row = [
        0x27, 0x00, 0x2d, 0x00, 0x05, 0x00, 0x16, 0x00, 0x05, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00,
        0xff, 0x14, 0x00, 0x00, 0x02, 0xfe, 0x80, 0xf0, 0xff, 0x00, 0x09, 0x20, 0x00, 0x00, 0x06,
        0x55, 0x03, 0x09, 0x00,
    ];
    let mut properties = crate::level_definition::GOAT_CLASS_PROPERTIES;
    properties.perception_radius = 2_000;
    properties.perception_cadence = 16;
    let config = GoatBehaviorConfig::from_parameter_record_with_properties(&row, properties)
        .expect("qualified source row with changed class perception");
    assert_eq!(
        (config.perception_radius, config.perception_cadence),
        (2_000, 16)
    );

    let mut altered = row;
    altered[28] = 1;
    assert!(
        GoatBehaviorConfig::from_parameter_record_with_properties(&altered, properties).is_err()
    );
    properties.perception_cadence = 0;
    assert!(GoatBehaviorConfig::from_parameter_record_with_properties(&row, properties).is_err());
}
