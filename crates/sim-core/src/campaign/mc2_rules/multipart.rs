//! MC2 multipart source behavior and parameters.

pub const MULTIPART_MODEL: u8 = 3;
pub const MULTIPART_ROAM_ACTION: u8 = 25;
pub const MULTIPART_ATTACK_ACTION: u8 = 26;
pub const MULTIPART_LINKED_ACTION: u8 = 27;
pub const MULTIPART_PRE_KILL_ACTION: u8 = 28;
pub const MULTIPART_KILL_ACTION: u8 = 29;
pub const MULTIPART_UNSUPPORTED_ACTION: u8 = 30;
pub const MULTIPART_STAGE_ACTION: u8 = 31;
pub const MULTIPART_SEGMENT_ACTION: u8 = 232;
pub const MULTIPART_LIFE: i32 = crate::level_definition::WORM_PROPERTIES.max_life;
pub const MULTIPART_TOTAL_MANA: i32 = crate::level_definition::WORM_PROPERTIES.max_mana();
pub const MULTIPART_HEAD_MANA: i32 = crate::level_definition::WORM_PROPERTIES.initial_mana();
pub const MULTIPART_SEGMENT_MANA: i32 = crate::level_definition::WORM_PROPERTIES.body_mana();
pub const MULTIPART_MIN_SPEED: i16 = crate::level_definition::WORM_PROPERTIES.minimum_speed;
pub const MULTIPART_MAX_SPEED: i16 = crate::level_definition::WORM_PROPERTIES.maximum_speed;
pub const MULTIPART_INITIAL_SPEED: i16 = crate::level_definition::WORM_PROPERTIES.initial_speed;
pub const MULTIPART_TURN_LIMIT: i16 = crate::level_definition::WORM_PROPERTIES.turn_limit;
pub const MULTIPART_GROUND_CLEARANCE: i16 = crate::level_definition::WORM_PROPERTIES.ground_clearance;
pub const MULTIPART_DESCENT: i16 = crate::level_definition::WORM_PROPERTIES.descent;
pub const MULTIPART_MAX_TILE_SLOPE: i32 = crate::level_definition::WORM_PROPERTIES.maximum_slope;
pub const MULTIPART_ALTERNATE_HEADING: i16 = 341;
pub const MULTIPART_TERRAIN_MASK: u32 = crate::level_definition::WORM_PROPERTIES.terrain_mask;
pub const MULTIPART_DECISION_CADENCE: u8 = crate::level_definition::WORM_PROPERTIES.scan_period;
pub const MULTIPART_RANGE: u32 = crate::level_definition::WORM_PROPERTIES.target_range;
pub const MULTIPART_VIEW_HALF_ANGLE: i16 = crate::level_definition::WORM_PROPERTIES.target_half_angle;
pub const MULTIPART_HEAD_RENDER_INDEX: u16 = 88;
pub const MULTIPART_HEAD_BASE_TMAP: u16 = 30;
pub const MULTIPART_HEAD_RENDER_MODE: u8 = 17;
pub const MULTIPART_HEAD_LOGICAL_HEIGHT: u16 = 180;
pub const MULTIPART_HEAD_COLLISION_HALF_WIDTH: i16 = 414;
pub const MULTIPART_HEAD_COLLISION_VERTICAL_OFFSET: i16 = 96;
pub const MULTIPART_HEAD_COLLISION_HALF_HEIGHT: i16 = 108;
pub const MULTIPART_SEGMENT_COUNT: usize = crate::level_definition::WORM_PROPERTIES.body_count;
pub const MULTIPART_SEGMENT_BASE_TMAP: u16 = 66;
pub const MULTIPART_SEGMENT_RENDER_MODE: u8 = 0;
pub const MULTIPART_SEGMENT_COLLISION_HALF_WIDTHS: [i16; MULTIPART_SEGMENT_COUNT] = [
    119, 131, 147, 159, 167, 167, 159, 151, 135, 127, 119, 104, 87, 71, 55, 47,
];

pub const MULTIPART_SEGMENT_TRAILING_DISTANCES: [i16; MULTIPART_SEGMENT_COUNT] = [
    148, 131, 147, 159, 167, 167, 159, 151, 135, 127, 119, 104, 87, 71, 55, 47,
];

pub const MULTIPART_SEGMENT_HALF_HEIGHTS: [i16; MULTIPART_SEGMENT_COUNT] = [
    97, 107, 120, 130, 136, 136, 130, 123, 110, 104, 97, 84, 71, 58, 45, 39,
];

pub const MULTIPART_SEGMENT_LOGICAL_HEIGHTS: [u16; MULTIPART_SEGMENT_COUNT] = [
    150, 165, 185, 200, 210, 210, 200, 190, 170, 160, 150, 130, 110, 90, 70, 60,
];

pub const MULTIPART_ATTACK_SOUND: u16 = 8;
