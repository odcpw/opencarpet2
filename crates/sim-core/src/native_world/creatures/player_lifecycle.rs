//! Source player death and banishment transitions.

#[cfg(feature = "mc2")]
mod campaign_bindings;
#[cfg(feature = "mc2")]
pub(crate) use campaign_bindings::*;

use crate::Position;
#[cfg(feature = "mc2")]
use crate::level_definition::PlayerKind;
use crate::level_definition::PlayerLifecycleProperties;
#[cfg(feature = "mc2")]
use crate::native_world::{EntitySnapshot, EntitySpecialRelation, PlayerSnapshot};

#[cfg(feature = "mc2")]
pub(crate) mod notifications;

/// Position and vertical velocity after the falling part of `sub_5E310`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Fall {
    pub position: Position,
    pub next_velocity: i16,
    pub grounded: bool,
}

/// Run after the player's flight body and before its source-position copy and
/// dying burst. The altitude plus descriptor clearance is compared as a
/// promoted signed integer, as in the source, before a position is narrowed.
pub(crate) fn fall(
    rules: PlayerLifecycleProperties,
    mut position: Position,
    old_velocity: i16,
    terrain_altitude: i16,
    clearance: i16,
) -> Fall {
    position.z = position.z.wrapping_add(old_velocity);
    let next_velocity = old_velocity
        .wrapping_sub(rules.fall_acceleration)
        .clamp(rules.terminal_fall_velocity, 0);
    let ground = i32::from(terrain_altitude) + i32::from(clearance);
    if i32::from(position.z) < ground {
        position.z = ground as i16;
    }
    Fall {
        position,
        next_velocity,
        grounded: i32::from(position.z) == ground,
    }
}

#[cfg(all(test, feature = "mc2"))]
mod tests {
    use super::{
        AiBanishment, camera, fall, finish_ai_banishment, scatter_current_sentinel_house,
        step_ai_banished,
    };
    use crate::Position;
    use crate::level_definition::PLAYER_LIFECYCLE_PROPERTIES as RULES;

    #[test]
    fn source_spawn_constructors_preserve_row_order_and_later_writes() {
        let mut positions = super::PlayerSpawnPositions::default();
        let first = Position {
            x: 128,
            y: 384,
            z: 11,
        };
        let later = Position {
            x: 640,
            y: 896,
            z: -20,
        };
        assert!(positions.write_source_constructor(4, first));
        assert!(positions.write_source_constructor(11, later));
        assert!(positions.write_source_constructor(4, later));
        assert!(!positions.write_source_constructor(3, first));
        assert!(!positions.write_source_constructor(12, first));
        assert_eq!(positions.get(0), Some(Position { z: 0, ..later }));
        assert_eq!(positions.get(7), Some(Position { z: 0, ..later }));
        assert_eq!(positions.get(1), Some(Position::default()));
        assert_eq!(positions.get(8), None);
    }

    #[test]
    fn falling_uses_source_velocity_and_promoted_ground_comparison() {
        let pose = Position {
            x: 10,
            y: 20,
            z: 100,
        };
        let airborne = fall(RULES, pose, -10, 70, 10);
        assert_eq!(
            (
                airborne.position.z,
                airborne.next_velocity,
                airborne.grounded
            ),
            (90, -12, false)
        );
        let landed = fall(RULES, pose, -25, 70, 10);
        assert_eq!(
            (landed.position.z, landed.next_velocity, landed.grounded),
            (80, -27, true)
        );
        // The source compares against 32_768 before narrowing its position;
        // this cannot be represented by i16 and is not a grounded equality.
        let edge = fall(RULES, pose, 0, i16::MAX, 1);
        assert_eq!(
            (edge.position.z, edge.next_velocity, edge.grounded),
            (i16::MIN, -2, false)
        );
        assert_eq!(fall(RULES, pose, -256, 0, 0).next_velocity, -256);
        let changed = crate::level_definition::PlayerLifecycleProperties {
            fall_acceleration: 5,
            ..RULES
        };
        assert_eq!(fall(changed, pose, -10, 70, 10).next_velocity, -15);
    }

    #[test]
    fn banished_camera_distinguishes_zero_killer_from_current_target() {
        let pose = Position {
            x: 100,
            y: 200,
            z: 400,
        };
        let orbit = camera(pose, 2_046, None, 50);
        assert_eq!((orbit.position.z, orbit.yaw), (306, 3));
        assert_eq!((orbit.entity_roll, orbit.entity_fov), (None, None));
        let target = camera(pose, 0, Some(pose), 50);
        assert_eq!((target.position.z, target.yaw), (50, 0));
        assert_eq!((target.entity_roll, target.entity_fov), (Some(0), Some(0)));
    }

    #[test]
    fn configured_ai_banishment_reads_current_a4_and_preserves_source_order() {
        let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/creatures-20261104-integration/current-owner-package/level23",
            )
            },
            std::path::PathBuf::from,
        );
        let campaign = crate::campaign::CampaignSession::open(
            package,
            crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
        )
        .expect("qualified whole Mission 23");
        let session = campaign.simulation();
        let mut actor = session.entities()[425].clone();
        let mut player = session
            .players()
            .iter()
            .find(|player| player.entity_index == 425)
            .expect("actual rival A4 carrier")
            .clone();
        let castle = u16::from_le_bytes([player.record[42], player.record[43]]);
        assert_ne!(castle, 0, "real rival has a current Castle address");
        actor.set_source_action(3);
        actor.set_source_dword_10(1_200);
        assert_eq!(
            step_ai_banished(&mut actor, &player).unwrap(),
            AiBanishment::Waiting
        );
        assert_eq!(actor.source_dword_10(), 1_199);
        actor.set_source_dword_10(i32::MIN);
        assert_eq!(
            step_ai_banished(&mut actor, &player).unwrap(),
            AiBanishment::Waiting
        );
        assert_eq!(actor.source_dword_10(), i32::MAX);
        actor.set_source_dword_10(0);
        assert_eq!(
            step_ai_banished(&mut actor, &player).unwrap(),
            AiBanishment::Revive {
                castle_slot: castle
            }
        );

        // Configured current-A4 exception: the old typed owner cache can still
        // contain the Castle, while the reached player word has become zero.
        assert!(session.world_objects().castle_for_owner(425).is_some());
        player.record[42..44].fill(0);
        assert!(player.set_banishment_state(1));
        assert_eq!(
            step_ai_banished(&mut actor, &player).unwrap(),
            AiBanishment::Banished { announce: true }
        );
        assert_eq!(
            player.banishment_state_0x006,
            Some(1),
            "notice precedes the source clear"
        );
        finish_ai_banishment(&mut player).unwrap();
        assert_eq!(player.banishment_state_0x006, Some(0));
        assert_eq!(
            step_ai_banished(&mut actor, &player).unwrap(),
            AiBanishment::Banished { announce: false }
        );
    }

    #[test]
    fn configured_marker_failure_retry_scatters_actual_slot_one_house_in_order() {
        let package = std::env::var_os("MC_LEVEL23_PACKAGE").map_or_else(
            || {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
                "../../private/generated/creatures-20261104-integration/current-owner-package/level23",
            )
            },
            std::path::PathBuf::from,
        );
        let mut campaign = crate::campaign::CampaignSession::open(
            package,
            crate::campaign::spec::CampaignSelection::ordinary(23).unwrap(),
        )
        .expect("qualified whole Mission 23");
        let live = &mut campaign.simulation_mut().session.state.live;
        let player_slot = 425_u16;
        let position = live.arena.entities[usize::from(player_slot)].position;
        let mut rng = live.arena.entities[usize::from(player_slot)].entity_rng;
        let mut expected_rng = rng;
        let original = *live
            .ordinary
            .houses
            .houses()
            .iter()
            .find(|house| house.entity_index == 1)
            .expect("the actual source slot1 is a House");
        for visit in 0..26_u8 {
            let draw = |value: u16| value.wrapping_mul(9_377).wrapping_add(9_439);
            expected_rng = draw(expected_rng);
            let x = (expected_rng & 0x01ff) as i16 - 256;
            expected_rng = draw(expected_rng);
            let y = (expected_rng & 0x01ff) as i16 - 256;
            expected_rng = draw(expected_rng);
            assert!(
                scatter_current_sentinel_house(
                    &mut live.arena,
                    &mut live.ordinary.houses,
                    &mut live.terrain,
                    player_slot,
                    position,
                    &mut rng
                )
                .unwrap()
            );
            let house = live
                .ordinary
                .houses
                .houses()
                .iter()
                .find(|house| house.entity_index == 1)
                .unwrap();
            let expected_position = Position {
                x: position.x.wrapping_add_signed(x),
                y: position.y.wrapping_add_signed(y),
                z: position.z,
            };
            assert_eq!(
                (
                    rng,
                    live.arena.entities[usize::from(player_slot)].entity_rng
                ),
                (expected_rng, expected_rng)
            );
            assert_eq!(
                (
                    house.action,
                    house.control_flags & 1,
                    house.position,
                    house.life
                ),
                (
                    original.action.wrapping_add(visit + 1),
                    0,
                    expected_position,
                    i32::from(expected_rng % 90) + 200
                )
            );
            let raw = &live.arena.entities[1];
            assert_eq!(
                (raw.action, raw.control_flags & 1, raw.position, raw.life),
                (house.action, 0, house.position, house.life)
            );
            assert!(
                live.arena
                    .map_chains
                    .entity_chain(
                        (expected_position.x >> 8) as u8,
                        (expected_position.y >> 8) as u8
                    )
                    .contains(&1)
            );
        }
    }
}
