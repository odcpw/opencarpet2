use super::{DayIndexedFrameAssets, DayIndexedFrameState, tests::generated_path};
use crate::{
    PlayerCommand,
    campaign::{CampaignSession, spec::CampaignSelection},
};

#[test]
fn night_spire_exit_turns_the_world_before_zooming_on_a_fixed_flight_tick() {
    let root = generated_path("settlement-20261105-integration/owner-closed-v6");
    let cache = root.join("environment-complete/cache-level1");
    let mut game = CampaignSession::open_with_owner_cache(
        root.join("level1"),
        &cache,
        CampaignSelection::LEVEL1,
    )
    .unwrap();
    let sim = game.simulation_mut();
    // Admit the retail exit group and stage the arriving player's pose. The
    // trigger, portal, turn rate, camera and indexed frames remain live.
    sim.activate_authored_group_prerequisite_for_test(4)
        .unwrap();
    let trigger = sim
        .world_objects()
        .authored_switch_producers()
        .iter()
        .find(|row| row.active && row.authored_index == 137)
        .unwrap()
        .position;
    let portal = sim
        .world_objects()
        .authored_class14()
        .iter()
        .find(|row| row.active && row.model == 3)
        .unwrap()
        .position;
    let player = sim.state.entity_index;
    let mut arrival = trigger;
    arrival.x = arrival.x.wrapping_add(128);
    sim.set_entity_position(player, arrival).unwrap();
    let away = (crate::heading_for_positions(arrival, portal) as i16 + 768) & 2047;
    sim.set_level2_player_aim_for_test(away, 0);
    let assets = DayIndexedFrameAssets::load(&cache).unwrap();
    let mut frames = DayIndexedFrameState::new(game.generation());
    let mut previous = None;
    let mut turned = false;
    let mut zoomed = false;
    for _ in 0..350 {
        game.step(PlayerCommand::default(), 0);
        let sim = game.simulation();
        let exit = sim.level_exit_sequence();
        if !exit.active {
            continue;
        }
        let frame = frames
            .render_current(game.inspection(), sim, &assets, game.generation())
            .unwrap();
        let yaw = sim.source_camera_pose().yaw;
        if let Some((last_tick, last_yaw, last_scene, last_fov)) = previous.as_ref() {
            if exit.phase == 3 && frame.tick == *last_tick && yaw != *last_yaw {
                assert_ne!(
                    &frame.scene_indices, last_scene,
                    "the rotating camera must move visible world pixels"
                );
                turned = true;
            }
            if exit.camera_fov < *last_fov {
                assert!(
                    turned,
                    "the world must turn toward the portal before zoom begins"
                );
                assert_ne!(&frame.scene_indices, last_scene);
                zoomed = true;
                break;
            }
        }
        previous = Some((frame.tick, yaw, frame.scene_indices, exit.camera_fov));
    }
    assert!(turned && zoomed);
}
