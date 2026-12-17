//! Decoded records from the MC2 authored level table.

use crate::Position;

pub const AUTHORED_FEATURE_COUNT: usize = 1_200;

pub const AUTHORED_FEATURE_BYTES: usize = 20;

pub const AUTHORED_FEATURE_OFFSET: usize = 1_091;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthoredFeature {
    pub index: u16,
    pub kind: u16,
    pub subtype: i16,
    pub tile_x: u16,
    pub tile_y: u16,
    pub activation_group: i16,
    pub word_10: u16,
    pub stage_tag: i16,
    pub parameter_1: u16,
    pub parameter_2: u16,
    pub parameter_3: u16,
}

impl AuthoredFeature {
    #[must_use]
    pub const fn world_position(self, z: i16) -> Position {
        Position {
            // `sub_4A310` activates authored records at the center of their
            // 256-unit map cell, not at its north-west corner.
            x: (self.tile_x << 8).wrapping_add(128),
            y: (self.tile_y << 8).wrapping_add(128),
            z,
        }
    }
}

pub(crate) fn parse_authored_features(bytes: &[u8]) -> Result<Vec<AuthoredFeature>, String> {
    let required = AUTHORED_FEATURE_OFFSET + AUTHORED_FEATURE_COUNT * AUTHORED_FEATURE_BYTES;
    if bytes.len() < required {
        return Err(format!(
            "authored level too short for feature table: {} < {required}",
            bytes.len()
        ));
    }
    let mut features = Vec::with_capacity(AUTHORED_FEATURE_COUNT);
    for index in 0..AUTHORED_FEATURE_COUNT {
        let offset = AUTHORED_FEATURE_OFFSET + index * AUTHORED_FEATURE_BYTES;
        let bytes = &bytes[offset..offset + AUTHORED_FEATURE_BYTES];
        features.push(AuthoredFeature {
            index: u16::try_from(index).expect("1,200 authored features fit u16"),
            kind: u16::from_le_bytes([bytes[0], bytes[1]]),
            subtype: i16::from_le_bytes([bytes[2], bytes[3]]),
            tile_x: u16::from_le_bytes([bytes[4], bytes[5]]),
            tile_y: u16::from_le_bytes([bytes[6], bytes[7]]),
            activation_group: i16::from_le_bytes([bytes[8], bytes[9]]),
            word_10: u16::from_le_bytes([bytes[10], bytes[11]]),
            stage_tag: i16::from_le_bytes([bytes[12], bytes[13]]),
            parameter_1: u16::from_le_bytes([bytes[14], bytes[15]]),
            parameter_2: u16::from_le_bytes([bytes[16], bytes[17]]),
            parameter_3: u16::from_le_bytes([bytes[18], bytes[19]]),
        });
    }
    Ok(features)
}
