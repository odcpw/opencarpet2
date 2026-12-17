#[test]
fn cave_flight_uses_live_player_collision_height_not_camera_angle() {
    let generated = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../private/generated");
    let campaign = CampaignSession::open_with_owner_cache(
        generated.join("mc-bhq6-ordinary-20261025-zclu5fjj/level4"),
        generated.join("mc-oi62-environment-level4-audio-v3"),
        CampaignSelection::ordinary(4).unwrap(),
    ).expect("qualified Spider Cave and source player");
    let mut current = campaign.simulation().clone();
    let owner = current.state.entity_index;
    let start = Position { x: 32_768, y: 32_768, z: 768 };
    current.set_entity_position(owner, start).unwrap();
    {
        let terrain = current.canonical_terrain_mut();
        terrain.planes.terrain_types.fill(2);
        terrain.planes.ground_heights.fill(15);
        terrain.planes.secondary_heights.fill(94);
        terrain.planes.angles.fill(0);
    }
    let player = &mut current.session.state.live.arena.entities[usize::from(owner)];
    assert_eq!(player.array_fov(), 100, "the original player owns its 100-unit collision half-height");
    player.fov = 2003;
    player.record[38..40].copy_from_slice(&2003_i16.to_le_bytes());
    current.state.entity_fov = 2003;
    current.state.yaw = 0;
    current.state.actual_speed = 32;
    current.state.target_speed = 32;

    let mut historical = current.clone();
    historical.session.state.live.core.context.historical_cave_collision_extent = true;
    let old = historical.step_outer_turn(PlayerCommand::default(), 0);
    assert!(old.iter().any(|visit| visit.movement_resolution == "rejected-and-stopped"),
        "the recorded orientation-based rule rejects this otherwise open gap");
    assert_eq!(historical.state.position, start);
    assert_eq!(historical.state.target_speed, 0);

    let evidence = current.step_outer_turn(PlayerCommand::default(), 0);
    assert!(evidence.iter().any(|visit| visit.movement_resolution == "accepted"),
        "the same player and terrain clear the source collision extent");
    assert_ne!(current.state.position.y, start.y);
    assert_eq!(current.state.entity_fov, 2003, "the camera orientation is not rewritten");
    assert_eq!(current.session.state.live.core.context.cave_collision_half_height, Some(100));
}
