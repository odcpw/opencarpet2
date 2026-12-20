//! MC2 Goat constructor and default perception properties.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GoatClassProperties {
    pub max_life: i32,
    pub initial_mana: i32,
    /// Source constructor's word_0x88, retained independently of actual speed.
    pub minimum_speed: i16,
    /// Source constructor's word_0x8A and initial actual speed.
    pub maximum_speed: i16,
    pub collision_half_extent: i16,
    pub render_parameter_index: u16,
    pub perception_cadence: u16,
    pub perception_radius: u16,
}

/// `AddCreature_4B490` and the live source descriptor 98. The original's
/// minimum/maximum field names are preserved even though 54 is greater than 18.
pub const GOAT_CLASS_PROPERTIES: GoatClassProperties = GoatClassProperties {
    max_life: 600,
    initial_mana: 300,
    minimum_speed: 54,
    maximum_speed: 18,
    collision_half_extent: 75,
    render_parameter_index: 238,
    perception_cadence: 32,
    perception_radius: 1_536,
};

// Invalid class defaults must fail at build time, before a runtime cadence
// becomes a zero divisor or an invalid constructor is published.
const _: () = {
    assert!(GOAT_CLASS_PROPERTIES.max_life > 0);
    assert!(GOAT_CLASS_PROPERTIES.minimum_speed > 0);
    assert!(GOAT_CLASS_PROPERTIES.maximum_speed > 0);
    assert!(GOAT_CLASS_PROPERTIES.perception_cadence > 0);
    assert!(GOAT_CLASS_PROPERTIES.perception_cadence <= 256);
    assert!(GOAT_CLASS_PROPERTIES.perception_radius > 0);
};
