use super::*;

#[test]
fn source_steps_pan_once_and_fly_three_times_per_presentation() {
    let mut motion = MapMotion::default();
    let mut viewport = [10, 0];
    motion.pan(viewport, [0, 0]);
    for expected in [[6, 0], [2, 0], [0, 0], [0, 0]] {
        assert_eq!(motion.advance(33_334, &mut viewport, None), None);
        assert_eq!(viewport, expected);
    }
    assert!(!motion.active());

    assert!(motion.travel("mission".into(), Some([100, 100]), [131, 118]));
    assert_eq!(motion.advance(33_334, &mut viewport, None), None);
    assert_eq!(motion.traveler().unwrap().0, [106, 102]);
    for _ in 0..4 {
        assert_eq!(motion.advance(33_334, &mut viewport, None), None);
    }
    assert_eq!(motion.traveler().unwrap().0[0], 130);
    assert_eq!(
        motion.advance(33_334, &mut viewport, None).as_deref(),
        Some("mission")
    );
    assert_eq!(motion.advance(33_334, &mut viewport, None), None);
}

#[test]
fn source_edge_pan_accelerates_only_on_menu_presentations() {
    let mut motion = MapMotion::default();
    let mut viewport = [200, 100];
    for x in [200, 204, 212, 224, 240, 260, 284, 308] {
        assert_eq!(
            motion.advance(33_334, &mut viewport, Some([638, 400])),
            None
        );
        assert_eq!(viewport, [x, 100]);
    }
    motion.advance(33_334, &mut viewport, Some([320, 240]));
    motion.advance(33_334, &mut viewport, Some([0, 240]));
    assert_eq!(viewport, [308, 100]);
}

#[test]
fn browser_map_inserts_positions_between_source_presentations() {
    let mut motion = MapMotion::default();
    let mut viewport = [10, 0];
    motion.pan(viewport, [0, 0]);
    motion.advance(16_667, &mut viewport, None);
    assert_eq!(viewport, [10, 0]);
    assert_eq!(motion.browser_viewport(viewport), [8, 0]);
    motion.advance(16_667, &mut viewport, None);
    assert_eq!(viewport, [6, 0]);
    assert_eq!(motion.browser_viewport(viewport), viewport);
    motion.advance(16_667, &mut viewport, None);
    assert_eq!(motion.browser_viewport(viewport), [4, 0]);

    let mut motion = MapMotion::default();
    motion.travel("mission".into(), Some([100, 100]), [150, 100]);
    motion.advance(33_334, &mut viewport, None);
    let (position, sprite) = motion.traveler().unwrap();
    motion.advance(16_667, &mut viewport, None);
    assert_eq!(motion.traveler(), Some((position, sprite)));
    assert_eq!(motion.browser_traveler(), Some(([position[0] + 3, position[1]], sprite)));
}

#[test]
fn wizard_uses_the_source_sprite_clock_and_live_heading() {
    let mut motion = MapMotion::default();
    let mut viewport = [0, 0];
    motion.travel("mission".into(), Some([100, 100]), [400, 200]);
    assert_eq!(motion.traveler(), None);
    for expected in [30, 30, 30, 30, 30, 31, 31, 31, 31, 31, 32] {
        motion.advance(33_334, &mut viewport, None);
        assert_eq!(motion.traveler().unwrap().1, expected);
    }

    motion.travel("shallow".into(), Some([100, 100]), [154, 102]);
    for expected in [30, 30, 30, 30, 25, 26] {
        motion.advance(33_334, &mut viewport, None);
        assert_eq!(motion.traveler().unwrap().1, expected);
    }
}
