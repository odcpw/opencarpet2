//! Source-ordered minimap classification and map-space geometry.

use crate::{FlightState, Position, SIN_16_16, heading_for_positions, legacy_sqrt, move_entity};

/// Only the source fields read by map presentation cross this boundary.
#[derive(Clone, Copy)]
struct MapView {
    position: Position,
    yaw: i16,
    tick: u64,
    entity_index: u16,
}

impl From<&FlightState> for MapView {
    fn from(player: &FlightState) -> Self {
        Self {
            position: player.position,
            yaw: player.yaw,
            tick: player.tick,
            entity_index: player.entity_index,
        }
    }
}

pub const MINIMAP_MAX_MARKS: usize = 16;
pub const MINIMAP_MAX_ENTITY_COMMANDS: usize = 1_152;
pub const MINIMAP_COMMAND_DOT: u8 = 1;
pub const MINIMAP_COMMAND_SPRITE: u8 = 2;
pub const MINIMAP_COMMAND_BLEND_PIXEL: u8 = 3;
pub const MINIMAP_ANCHOR_TOP_LEFT: u8 = 1;
pub const MINIMAP_ANCHOR_BOTTOM_LEFT: u8 = 2;
pub const MINIMAP_ANCHOR_BOTTOM_CENTER: u8 = 3;

/// Resolved source-arena row passed through the MC2
/// `DrawMinimapEntities_B_61A00` visual classifier.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MinimapEntityInput {
    pub source_slot: u16,
    pub class: u8,
    pub model: u8,
    pub action: u8,
    pub phase: u8,
    pub control_flags: u32,
    pub source_id: u16,
    pub source_id_is_player: bool,
    pub source_id_is_local_player: bool,
    pub player_link: u16,
    pub player_link_is_player: bool,
    pub player_link_is_local_player: bool,
    pub parent_id: u16,
    pub stage_var_2: i8,
    pub word_32: u16,
    pub position: Position,
    pub active: bool,
}

/// One source-ordered raster operation. Aperture admission is intentionally a
/// presentation concern because its scanline mask comes from owner HSPRN and
/// TABLESN data; classification, source order, projection and phase stay here.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MinimapEntityCommand {
    pub source_slot: u16,
    pub x: i16,
    pub y: i16,
    pub selector: u16,
    pub kind: u8,
    pub palette_index: u8,
    pub size: u8,
    pub anchor: u8,
    pub help_selector: u8,
}

/// Exact Night-map visual classifier for the normal 128x128 Level 1 minimap.
#[must_use]
pub fn minimap_entity_command(
    player: &FlightState,
    input: MinimapEntityInput,
) -> Option<MinimapEntityCommand> {
    minimap_entity_command_with_visibility(player, input, false)
        .and_then(|(command, visible)| visible.then_some(command))
}

/// Exact entity classifier projected into the VGA1 full-map writer.
#[must_use]
pub fn map_entity_command(
    player: &FlightState,
    input: MinimapEntityInput,
) -> Option<MinimapEntityCommand> {
    minimap_entity_command_with_visibility(player, input, true)
        .and_then(|(command, visible)| visible.then_some(command))
}

/// Classify a map subject independently of whether its source dot is drawn.
/// Marker stones still publish help during the invisible half of their blink.
#[must_use]
pub fn minimap_entity_command_with_visibility(
    player: &FlightState,
    input: MinimapEntityInput,
    full_map: bool,
) -> Option<(MinimapEntityCommand, bool)> {
    let player = MapView::from(player);
    let (width, height, scaling) = if full_map {
        (191, 200, 408)
    } else {
        (128, 128, 256)
    };
    if !input.active || input.source_slot == 0 {
        return None;
    }
    const NIGHT_GENERIC: u8 = 0x84;
    const NIGHT_ENTITY: u8 = 176;
    const PLAYER_PRIMARY: u8 = 164;
    const PLAYER_SECONDARY: u8 = 170;
    const CIVILIANS: u8 = 23;
    const MARKER_STONE: u8 = 23;
    const UNPOSSESSED_BUILDING: u8 = 177;
    const UNPOSSESSED_BUILDING_2: u8 = 215;
    const SPELLS: u8 = 119;
    const CREATURE: u8 = 176;
    let phase_2 = (player.tick / 2) & 1 != 0;
    let phase_3 = (player.tick / 3) & 1 != 0;
    let mut palette = 0_u8;
    let mut selector = 0_u16;
    let mut size = 1_u8;
    let mut help = 0_u8;
    let mut visible = true;

    match input.class {
        2 => match input.model {
            0 => palette = NIGHT_GENERIC,
            1 => {
                help = 27;
                visible = if full_map { phase_2 } else { phase_3 };
                palette = MARKER_STONE;
            }
            2 => {
                palette = if phase_2 {
                    UNPOSSESSED_BUILDING
                } else {
                    NIGHT_GENERIC
                };
                help = 22;
            }
            3 => return None,
            _ => palette = NIGHT_GENERIC,
        },
        3 => match input.model {
            2 if input.source_id_is_player => {
                selector = 58;
                help = if input.source_id_is_local_player {
                    24
                } else {
                    25
                };
            }
            3 if input.source_id_is_local_player || input.player_link_is_local_player => {
                selector = 66;
                help = 23;
            }
            _ => return None,
        },
        4 | 6 | 7 | 8 | 13 => return None,
        5 => {
            if input.action == 180
                || (232..=234).contains(&input.action)
                || input.control_flags & 1 != 0
            {
                return None;
            }
            if input.source_id != input.source_slot && input.source_id_is_player {
                palette = PLAYER_SECONDARY;
            } else if (12..=14).contains(&input.model) {
                palette = CIVILIANS;
            } else {
                palette = NIGHT_ENTITY;
                if input.model == 22 {
                    if !input.player_link_is_local_player {
                        help = 18;
                    }
                } else if !((input.stage_var_2 == 13 || input.stage_var_2 == 14)
                    && input.parent_id == player.entity_index)
                {
                    help = 19;
                }
            }
        }
        9 => {
            palette = if input.source_id_is_player {
                PLAYER_PRIMARY
            } else {
                UNPOSSESSED_BUILDING_2
            };
        }
        10 => match input.model {
            18 | 86 | 87 => return None,
            34 => {
                size = 2;
                palette = if input.source_id_is_player {
                    PLAYER_PRIMARY
                } else {
                    UNPOSSESSED_BUILDING_2
                };
            }
            39 | 57 => {
                if input.player_link_is_player {
                    palette = if phase_3 {
                        PLAYER_PRIMARY
                    } else {
                        PLAYER_SECONDARY
                    };
                } else {
                    palette = 0xe8;
                    help = 18;
                }
            }
            45 => {
                if input.player_link_is_player {
                    palette = if phase_3 {
                        PLAYER_PRIMARY
                    } else {
                        PLAYER_SECONDARY
                    };
                } else {
                    palette = if input.source_id_is_player {
                        PLAYER_PRIMARY
                    } else {
                        UNPOSSESSED_BUILDING_2
                    };
                    help = 21;
                }
            }
            78 => {
                if input.word_32 != player.entity_index {
                    return None;
                }
                palette = if phase_3 {
                    PLAYER_PRIMARY
                } else {
                    PLAYER_SECONDARY
                };
            }
            _ => {
                palette = if input.source_id_is_player {
                    PLAYER_PRIMARY
                } else {
                    UNPOSSESSED_BUILDING_2
                };
            }
        },
        11 => match input.model {
            12 => {
                selector = 83;
                help = 83;
            }
            31 => {
                selector = 84;
                help = 83;
            }
            _ => return None,
        },
        12 | 15 => {
            if input.control_flags & 1 != 0 {
                return None;
            }
            palette = SPELLS;
            help = 20;
        }
        14 => {
            if input.model != 5 {
                return None;
            }
            palette = if phase_3 { SPELLS } else { CREATURE };
        }
        _ => return None,
    }

    let (x, y) = project_map_view(player, input.position, width, height, scaling);
    Some((
        MinimapEntityCommand {
            source_slot: input.source_slot,
            x,
            y,
            selector,
            kind: if selector == 0 {
                MINIMAP_COMMAND_DOT
            } else {
                MINIMAP_COMMAND_SPRITE
            },
            palette_index: palette,
            size,
            anchor: if selector == 0 {
                MINIMAP_ANCHOR_TOP_LEFT
            } else if selector < 60 {
                MINIMAP_ANCHOR_BOTTOM_LEFT
            } else {
                MINIMAP_ANCHOR_BOTTOM_CENTER
            },
            help_selector: help,
        },
        visible,
    ))
}

/// Source-style dotted castle rope samples drawn before the entity-slot walk.
/// The aperture owns the first-invalid-sample stop; the generated samples are
/// therefore bounded to the projected endpoint and remain presentation-data
/// independent.
#[must_use]
pub fn minimap_castle_rope_pixels(player: &FlightState, castle: Position) -> Vec<(i16, i16)> {
    castle_rope_pixels_for_view(MapView::from(player), castle, 128, 128, 256)
}

#[must_use]
pub fn map_castle_rope_pixels(player: &FlightState, castle: Position) -> Vec<(i16, i16)> {
    castle_rope_pixels_for_view(MapView::from(player), castle, 191, 200, 408)
}

fn castle_rope_pixels_for_view(
    player: MapView,
    castle: Position,
    width: i32,
    height: i32,
    scaling: i32,
) -> Vec<(i16, i16)> {
    let (start_x, start_y) = project_map_view(player, player.position, width, height, scaling);
    let (end_x, end_y) = project_map_view(player, castle, width, height, scaling);
    let start = Position {
        x: start_x.cast_unsigned(),
        y: start_y.cast_unsigned(),
        z: 0,
    };
    let end = Position {
        x: end_x.cast_unsigned(),
        y: end_y.cast_unsigned(),
        z: 0,
    };
    let distance = minimap_objective_distance(start, end);
    let heading =
        i16::try_from(heading_for_positions(start, end)).expect("screen heading fits i16");
    let mut pixels = Vec::new();
    let mut offset = i32::try_from(player.tick & 3).expect("rope phase fits i32");
    while offset <= i32::try_from(distance).expect("screen distance fits i32") {
        let mut sample = start;
        move_entity(
            &mut sample,
            heading,
            0,
            i16::try_from(offset).expect("128x128 rope distance fits i16"),
        );
        pixels.push((sample.x.cast_signed(), sample.y.cast_signed()));
        offset += 4;
    }
    pixels
}

/// Source-projected Level 1 objective marks consumed after the entity pass of
/// `DrawMinimap_B_61B20`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MinimapMarks {
    pub mark_count: u8,
    pub mark_pulse: bool,
    pub arrow_valid: bool,
    pub arrow_visible: bool,
    pub mark_x: [i16; MINIMAP_MAX_MARKS],
    pub mark_y: [i16; MINIMAP_MAX_MARKS],
    pub mark_colour: [u8; MINIMAP_MAX_MARKS],
    pub mark_help_selector: [u8; MINIMAP_MAX_MARKS],
    /// Seven `(x, y)` pairs in source viewport coordinates.
    pub arrow_xy: [i16; 14],
}

impl Default for MinimapMarks {
    fn default() -> Self {
        Self {
            mark_count: 0,
            mark_pulse: false,
            arrow_valid: false,
            arrow_visible: false,
            mark_x: [0; MINIMAP_MAX_MARKS],
            mark_y: [0; MINIMAP_MAX_MARKS],
            mark_colour: [0; MINIMAP_MAX_MARKS],
            mark_help_selector: [0; MINIMAP_MAX_MARKS],
            arrow_xy: [0; 14],
        }
    }
}

pub fn minimap_objective_distance(from: Position, to: Position) -> u32 {
    let dx = i32::from(to.x.wrapping_sub(from.x).cast_signed());
    let dy = i32::from(to.y.wrapping_sub(from.y).cast_signed());
    legacy_sqrt(
        u32::try_from(dx * dx)
            .expect("wrapped X square fits u32")
            .wrapping_add(u32::try_from(dy * dy).expect("wrapped Y square fits u32")),
    )
}

/// Source objective-arrow geometry shared by campaign and retained mission views.
/// Coordinates remain in the caller's map space; no state or RNG is advanced.
pub fn minimap_objective_arrow(
    player: &FlightState,
    target: Position,
    width: i32,
    height: i32,
    scaling: i32,
) -> [i16; 14] {
    let player = MapView::from(player);
    let distance = minimap_objective_distance(player.position, target);
    let heading = i16::try_from(heading_for_positions(player.position, target))
        .expect("legacy heading fits i16");
    let mut arrow_distance = i32::try_from(distance).expect("wrapped XY distance fits i32") - 512;
    if arrow_distance > 15_872 {
        arrow_distance = 15_872;
    }
    let mut anchor = player.position;
    move_entity(
        &mut anchor,
        heading,
        0,
        i16::try_from(arrow_distance).expect("clamped arrow distance fits i16"),
    );
    let (anchor_x, anchor_y) = project_map_view(player, anchor, width, height, scaling);
    let relative = usize::from(heading.wrapping_sub(player.yaw).cast_unsigned() & 0x07ff);
    let sine = i64::from(SIN_16_16[relative]);
    let cosine = i64::from(SIN_16_16[relative + 512]);
    const BASE: [(i16, i16); 7] = [
        (0, 0),
        (9, 13),
        (-9, 13),
        (4, 13),
        (4, 23),
        (-4, 23),
        (-4, 13),
    ];
    let mut arrow_xy = [0; 14];
    for (ordinal, (base_x, base_y)) in BASE.into_iter().enumerate() {
        let (rotated_x, rotated_y) = if ordinal == 0 {
            (0_i64, 0_i64)
        } else {
            let scaled_x = i64::from(base_x) * 16;
            let scaled_y = i64::from(base_y) * 16;
            (
                (cosine * scaled_x - sine * scaled_y) >> 20,
                (cosine * scaled_y + sine * scaled_x) >> 20,
            )
        };
        arrow_xy[ordinal * 2] = anchor_x.wrapping_add(rotated_x as i16);
        arrow_xy[ordinal * 2 + 1] = anchor_y.wrapping_add(rotated_y as i16);
    }
    arrow_xy
}

pub fn minimap_project(
    player: &FlightState,
    target: Position,
    side: i32,
    scaling: i32,
) -> (i16, i16) {
    minimap_project_rect(player, target, side, side, scaling)
}

pub(crate) fn minimap_project_rect(
    player: &FlightState,
    target: Position,
    width: i32,
    height: i32,
    scaling: i32,
) -> (i16, i16) {
    project_map_view(MapView::from(player), target, width, height, scaling)
}

fn project_map_view(
    player: MapView,
    target: Position,
    width: i32,
    height: i32,
    scaling: i32,
) -> (i16, i16) {
    let inverse_scale = 0x1_0000 / scaling;
    let angle = usize::from(player.yaw.cast_unsigned() & 0x07ff);
    let axis_down = (-i64::from(inverse_scale) * i64::from(SIN_16_16[angle])) >> 16;
    let axis_right = (i64::from(inverse_scale) * i64::from(SIN_16_16[angle + 512])) >> 16;
    let dx = i64::from(target.x.wrapping_sub(player.position.x).cast_signed());
    let dy = i64::from(target.y.wrapping_sub(player.position.y).cast_signed());
    let x = i64::from(width / 2) + ((dx * axis_right - dy * axis_down) >> 16);
    let y = i64::from(height / 2) + ((axis_right * dy + axis_down * dx) >> 16);
    (x as i16, y as i16)
}
