use super::*;

struct FlatWorld;

impl FlightWorld for FlatWorld {
    fn ground_height(&self, _position: Position) -> i16 {
        0
    }
    fn ceiling_height(&self, _position: Position) -> Option<i16> {
        None
    }
    fn material_mask(&self, _position: Position) -> u32 {
        0
    }
    fn angle_flags(&self, _tile: crate::Tile) -> u8 {
        0
    }
}

#[test]
fn secret_exit_sets_transition_bit_without_changing_ordinary_result() {
    for secret in [false, true] {
        let mut sequence = LevelExitSequence {
            active: true,
            phase: 12,
            ..LevelExitSequence::default()
        };
        let mut player = FlightState::default();
        let mut context = FlightContext::default();
        let effects = if secret {
            sequence.advance_secret(
                &FlatWorld,
                FlightProfile::OUTDOOR,
                &mut player,
                &mut context,
                None,
            )
        } else {
            sequence.advance(
                &FlatWorld,
                FlightProfile::OUTDOOR,
                &mut player,
                &mut context,
                None,
            )
        };
        let expected = if secret { 26 } else { 10 };
        assert_eq!(
            effects,
            vec![LevelExitEffect::Completed {
                result_code: expected
            }]
        );
        assert_eq!(sequence.player_status_flags, expected);
        assert!(sequence.complete);
        assert!(!sequence.active);
        assert!(
            sequence
                .advance_secret(
                    &FlatWorld,
                    FlightProfile::OUTDOOR,
                    &mut player,
                    &mut context,
                    None,
                )
                .is_empty()
        );
    }
}

#[test]
fn ordinary_exit_result_follows_the_retained_parent_route() {
    for (route, expected) in [
        (OrdinaryExitRoute::CampaignMap, 10),
        (OrdinaryExitRoute::UnfinishedSecretContinuation, 26),
        (OrdinaryExitRoute::SecretReturnFromParentContinuation, 26),
    ] {
        let mut sequence = LevelExitSequence {
            ordinary_exit_route: route,
            active: true,
            phase: 12,
            ..LevelExitSequence::default()
        };
        let effects = sequence.advance(
            &FlatWorld,
            FlightProfile::OUTDOOR,
            &mut FlightState::default(),
            &mut FlightContext::default(),
            None,
        );
        assert_eq!(
            effects,
            vec![LevelExitEffect::Completed {
                result_code: expected
            }]
        );
        assert_eq!(sequence.result_code, expected);
    }
}

#[test]
fn exit_sound_pose_precedes_altitude_epilogue_and_follows_acceleration_motion() {
    let start = Position {
        x: 10_000,
        y: 10_000,
        z: 1_024,
    };
    for phase in [0, 6, 8] {
        let mut sequence = LevelExitSequence {
            active: true,
            phase,
            portal_entity_index: 1,
            ..LevelExitSequence::default()
        };
        let mut player = FlightState {
            position: start,
            ..FlightState::default()
        };
        let portal = Position {
            x: 10_000,
            y: 20_000,
            z: 1_024,
        };
        let effects = sequence.advance(
            &FlatWorld,
            FlightProfile::OUTDOOR,
            &mut player,
            &mut FlightContext::default(),
            Some(portal),
        );
        assert_eq!(player.position.z, start.z - 128);
        let sound_position = Position {
            z: start.z,
            ..player.position
        };
        assert_eq!(
            effects,
            vec![LevelExitEffect::PrepareSound {
                sound_id: if phase == 0 {
                    EXIT_SWITCH_SOUND
                } else {
                    EXIT_ACCELERATION_SOUND
                },
                position: sound_position,
            }]
        );
        if phase == 0 {
            assert_eq!(sound_position, start);
        } else {
            assert_ne!((sound_position.x, sound_position.y), (start.x, start.y));
        }
        assert_ne!(sound_position, player.position);
        // The next ordinary phase callback still moves/settles the player,
        // but neither phase1 nor phase7/9 emits another sound.
        let next = sequence.advance(
            &FlatWorld,
            FlightProfile::OUTDOOR,
            &mut player,
            &mut FlightContext::default(),
            Some(portal),
        );
        assert!(next.is_empty());
    }
}
