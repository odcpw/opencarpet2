use super::*;

#[test]
fn source_motion_turns_by_subtype_and_publishes_only_reached_proposals() {
    let (_, _, mut terrain, _, _, feature) = super::tests::mission_four();
    let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
    let mut counter = 0;
    let mut actor = construct(700, 1, 7, position, MapType::Cave, &mut counter).unwrap();
    actor.yaw = 0;
    actor.roll = 400;
    let sentinel = Position { x: 11, y: 22, z: 33 };
    terrain.set_source_predicted_position(sentinel);
    let ctx = SpiderContext {
        terrain: &terrain, targets: &[], sentinel: None, class3: &[], model20: &[], class5: &[],
        stage_runtime: None,
        damage_trace: None,
    };
    assert!(!move_actor(&mut actor, &ctx));
    assert_eq!(actor.yaw, 227, "descriptor89 subtype controls source58350");
    assert_eq!(ctx.terrain.source_predicted_position(), actor.position);

    actor.control_flags |= 0x800;
    ctx.terrain.set_source_predicted_position(sentinel);
    let held = actor.position;
    assert!(!move_actor(&mut actor, &ctx));
    assert_eq!(actor.position, held);
    assert_eq!(ctx.terrain.source_predicted_position(), sentinel);
    assert_eq!(actor.control_flags & 0x800, 0);

    // A configured Cave obstruction makes all four actual proposals fail.
    // The final source scratch still holds the fourth proposal, not held.
    drop(ctx);
    terrain.disaster_parts().0.angles.fill(8);
    actor.position = position;
    actor.yaw = 0;
    actor.speed = 256;
    let ctx = SpiderContext {
        terrain: &terrain, targets: &[], sentinel: None, class3: &[], model20: &[], class5: &[],
        stage_runtime: None,
        damage_trace: None,
    };
    let _ = move_actor(&mut actor, &ctx);
    assert_eq!(actor.position, position);
    assert_ne!(actor.control_flags & 0x40000, 0);
    assert_ne!(ctx.terrain.source_predicted_position(), position);
    assert_ne!(ctx.terrain.source_predicted_position(), sentinel);
}

#[test]
fn moving_and_stationary_peer_scans_use_opposite_source_cones() {
    let (_, _, terrain, _, _, feature) = super::tests::mission_four();
    let position = feature.world_position(terrain.ground_height(feature.world_position(0)));
    let mut counter = 0;
    let mut moving = construct(700, 1, 7, position, MapType::Cave, &mut counter).unwrap();
    moving.yaw = 0;
    moving.roll = 0;
    moving.phase = 0;
    moving.proximity = 1;
    let mut ahead = position;
    let mut behind = position;
    crate::move_entity(&mut ahead, 0, 0, 1024);
    crate::move_entity(&mut behind, 1024, 0, 1024);
    let ahead = construct(701, 1, 8, ahead, MapType::Cave, &mut counter).unwrap();
    let behind = construct(702, 1, 9, behind, MapType::Cave, &mut counter).unwrap();
    let targets = [behind, ahead].map(|peer| Target {
        slot: peer.slot, source_id: peer.source_id, class: 5, model: SOURCE_MODEL,
        life: peer.life, position: peer.position, ..Default::default()
    });
    let ctx = SpiderContext { terrain: &terrain, targets: &targets, sentinel: None,
        class3: &[], model20: &[702, 701], class5: &[], stage_runtime: None,
        damage_trace: None };
    let mut stationary = moving;
    stationary.action = 160;
    patrol(&mut moving, &ctx, &mut SpiderEffects::default(), true);
    assert_ne!(moving.position, position, "moving path uses the real source proposal");
    assert_eq!((moving.action, moving.previous), (163, 701), "moving scan selects ahead");
    patrol(&mut stationary, &ctx, &mut SpiderEffects::default(), false);
    assert_eq!((stationary.action, stationary.previous), (163, 702), "stationary scan keeps the reverse cone");
}
