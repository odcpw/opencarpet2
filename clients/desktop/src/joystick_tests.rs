use super::*;

#[test]
fn calibrated_axes_follow_source_dead_region_and_digital_half_range() {
    let mut prefs = PlayerPreferences::default();
    let old = serde_json::to_value(&prefs).unwrap();
    assert!(old.get("joystick_response").is_none() && old.get("joystick_calibration").is_none());
    assert_eq!(
        serde_json::from_value::<PlayerPreferences>(old).unwrap(),
        prefs
    );
    let calibration = JoystickCalibration {
        minimum: [-24_000, -16_000],
        center: [0, 0],
        maximum: [24_000, 16_000],
    };
    prefs.joystick_calibration = Some(calibration);
    assert_eq!(configured_axis(2_999, 0, &prefs), 0);
    assert_eq!(configured_axis(12_000, 0, &prefs), 63);
    assert_eq!(configured_axis(-12_000, 0, &prefs), -63);
    assert_eq!(configured_axis(21_000, 0, &prefs), 127);
    prefs.joystick_dead_zone = 25;
    assert_eq!(configured_axis(5_999, 0, &prefs), 0);
    assert!(configured_axis(12_000, 0, &prefs) > 0);
    prefs.joystick_response = JoystickResponse::Digital;
    assert_eq!(configured_axis(-12_001, 0, &prefs), -127);
    assert_eq!(configured_axis(-12_000, 0, &prefs), 0);
    assert_eq!(configured_axis(12_000, 0, &prefs), 0);
    assert_eq!(configured_axis(12_001, 0, &prefs), 127);
    prefs.joystick_calibration = Some(JoystickCalibration {
        minimum: [0, -1],
        center: [0, 0],
        maximum: [1, 1],
    });
    assert!(prefs.validate().is_err());
}
