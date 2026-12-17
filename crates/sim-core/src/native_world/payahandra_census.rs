//! Verification of the fixed-profile Payahandra reset census.
use super::*;

pub(super) fn validate_level2_ordinary_census(
    entities: &[EntitySnapshot],
    presentation: &PresentationSelectors,
) -> Result<()> {
    const PARAMETER_59: [u8; ENTITY_PARAMETER_BYTES] = [
        0, 0, 56, 0, 5, 0, 22, 0, 5, 0, 0, 7, 0, 0, 252, 255, 0, 1, 0, 2, 255, 255, 255, 255, 0,
        12, 50, 0, 0, 16, 0, 2, 0, 0,
    ];
    const PARAMETER_100: [u8; ENTITY_PARAMETER_BYTES] = [
        41, 0, 22, 0, 5, 0, 22, 0, 5, 0, 0, 1, 0, 0, 0, 255, 15, 0, 0, 2, 254, 254, 255, 255, 0, 9,
        40, 0, 0, 14, 0, 2, 9, 0,
    ];
    if presentation.entity_parameters.get(59) != Some(&PARAMETER_59)
        || presentation.entity_parameters.get(100) != Some(&PARAMETER_100)
    {
        return Err(NativeWorldError::new(
            "Level 2 ordinary resident/static parameter rows changed",
        ));
    }
    let particle = |index: u16| presentation.particles.get(usize::from(index)).copied();
    if particle(177)
        != Some(ParticleParameter {
            base_tmap: 96,
            word_2: 8492,
            word_4: 42,
            speed: 389,
            rotation_speed: 400,
            byte_10: 0,
            byte_11: -1,
            render_mode: 0,
            byte_13: 0,
        })
    {
        return Err(NativeWorldError::new(
            "Level 2 ordinary house particle row 177 changed",
        ));
    }
    if presentation.level_sprite_selectors.get(96) != Some(&255) {
        return Err(NativeWorldError::new(
            "Level 2 ordinary house particle selector 96 changed",
        ));
    }
    let expected_particles = [
        (
            39_u16,
            ParticleParameter {
                base_tmap: 79,
                word_2: 8492,
                word_4: 42,
                speed: 666,
                rotation_speed: 400,
                byte_10: 0,
                byte_11: 1,
                render_mode: 0,
                byte_13: 0,
            },
            0_u8,
        ),
        (
            239,
            ParticleParameter {
                base_tmap: 155,
                word_2: 8492,
                word_4: 42,
                speed: 90,
                rotation_speed: 200,
                byte_10: 0,
                byte_11: -1,
                render_mode: 20,
                byte_13: 0,
            },
            255,
        ),
        (
            241,
            ParticleParameter {
                base_tmap: 180,
                word_2: 8492,
                word_4: 42,
                speed: 116,
                rotation_speed: 250,
                byte_10: 0,
                byte_11: -1,
                render_mode: 20,
                byte_13: 0,
            },
            255,
        ),
        (
            242,
            ParticleParameter {
                base_tmap: 183,
                word_2: 8492,
                word_4: 42,
                speed: 116,
                rotation_speed: 250,
                byte_10: 0,
                byte_11: -1,
                render_mode: 20,
                byte_13: 0,
            },
            255,
        ),
        (
            271,
            ParticleParameter {
                base_tmap: 199,
                word_2: 8492,
                word_4: 42,
                speed: 96,
                rotation_speed: 300,
                byte_10: 0,
                byte_11: -1,
                render_mode: 20,
                byte_13: 0,
            },
            255,
        ),
    ];
    for (index, expected, selector) in expected_particles {
        if particle(index) != Some(expected)
            || presentation
                .level_sprite_selectors
                .get(usize::from(expected.base_tmap))
                != Some(&selector)
        {
            return Err(NativeWorldError::new(format!(
                "Level 2 ordinary presentation particle {index} changed"
            )));
        }
    }
    for (ordinal, index) in (1_u16..=22).enumerate() {
        let entity = entities
            .get(usize::from(index))
            .ok_or_else(|| NativeWorldError::new(format!("missing Level 2 house {index}")))?;
        if !entity.active
            || entity.class != 10
            || entity.model != 45
            || entity.action != 52
            || entity.source_word_10() != 2
            || entity.control_flags != 0x0000_000d
            || entity.particle_parameter_index != Some(177)
            || entity.parameter_relation != Some(59)
            || entity.special_relation != EntitySpecialRelation::GlobalSpecialState
            || entity.old_map_entity() != 0
            || entity.next_entity() != 0
            || sha256_hex(entity.record_bytes()) != LEVEL2_ORDINARY_HOUSE_RECORD_SHA256[ordinal]
        {
            return Err(NativeWorldError::new(format!(
                "Level 2 ordinary house census row {index} changed"
            )));
        }
    }
    for (ordinal, index) in LEVEL_TWO_VILLAGER_INDICES.iter().copied().enumerate() {
        let entity = entities
            .get(usize::from(index))
            .ok_or_else(|| NativeWorldError::new(format!("missing Level 2 villager {index}")))?;
        let expected_links = match index {
            77 => (0, 105),
            105 => (77, 0),
            97 => (0, 106),
            106 => (97, 0),
            _ => (0, 0),
        };
        let census_mismatch = !entity.active
            || entity.class != 5
            || entity.model != 13
            || entity.action != 105
            || entity.source_word_10() != 2
            || entity.control_flags != 0x0000_000c
            || entity.max_life != 1_000
            || entity.life != 1_000
            || entity.actual_speed != if index == 77 { 30 } else { 18 }
            || entity.parameter_relation != Some(100)
            || entity.special_relation != EntitySpecialRelation::GlobalSpecialState
            || entity.old_map_entity() != expected_links.0
            || entity.next_entity() != expected_links.1
            || !matches!(entity.particle_parameter_index, Some(239 | 241 | 242 | 271))
            || sha256_hex(entity.record_bytes()) != LEVEL2_ORDINARY_VILLAGER_RECORD_SHA256[ordinal];
        if census_mismatch {
            return Err(NativeWorldError::new(format!(
                "Level 2 ordinary villager census row {index} changed"
            )));
        }
    }
    Ok(())
}
