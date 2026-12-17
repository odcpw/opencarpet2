use super::*;
use crate::sim::MinimapMark;

fn assets() -> OriginalHudAssets {
    let help_rows = (72..=80).map(|row| (row, super::super::HelpRowDef {
        row_id: row, text_record: usize::from(row) + 262, duration: 50,
        age_threshold: if row == 80 { 140 } else { 600 },
        priority: if row == 80 { 4 } else { 3 }, x: 320, y: 80,
    })).collect();
    OriginalHudAssets {
        normal_blend: Vec::new(), aperture: vec![0; 256], objective_background: 0,
        text_color: 0, map_cross_color: 0, internal_level: 0, sprites: HashMap::new(),
        symbols: HashMap::new(), tiers: HashMap::new(), frame_sprites: [None, None, None],
        hfont3: HashMap::new(), font1: HashMap::new(), low_resolution: false, help_rows,
    }
}

fn stage(slot: u8, kind: i8, state: u8, text: u8) -> ObjectiveStageState {
    ObjectiveStageState { stage_slot: slot, stage_kind: kind, stage_state: state,
        text_selector: text, ..ObjectiveStageState::default() }
}

fn step(tracker: &mut MapHintTracker, assets: &OriginalHudAssets, tick: u64,
    objectives: &[ObjectiveStageState], effects: &[CampaignEffect], enabled: bool,
    paused: bool, suppressed: bool) {
    tracker.advance(assets, &RenderObservation { session_generation: 1, tick,
        ..RenderObservation::default() }, None, None, objectives, effects, enabled, paused, suppressed);
}

#[test]
fn objective_help_forced_request_waits_eight_frames_and_expires_after_fifty() {
    let assets = assets();
    let mut tracker = MapHintTracker::new();
    let stages = [stage(0, 5, 1, 0)];
    step(&mut tracker, &assets, 0, &stages, &[], true, false, true);
    let request = CampaignEffect { kind: 0x102, code: 5, value_0: 79, value_1: 8,
        ..CampaignEffect::default() };
    step(&mut tracker, &assets, 1, &stages, &[request], true, false, false);
    for tick in 2..=8 {
        step(&mut tracker, &assets, tick, &stages, &[], true, false, false);
        assert!(tracker.visible.is_none(), "help must wait for source delay at {tick}");
    }
    for tick in 9..=58 {
        step(&mut tracker, &assets, tick, &stages, &[], true, false, false);
        assert_eq!(tracker.visible.map(|hint| hint.row), Some(79), "source duration at {tick}");
    }
    step(&mut tracker, &assets, 59, &stages, &[], true, false, false);
    assert!(tracker.visible.is_none());
    step(&mut tracker, &assets, 60, &stages, &[request], true, false, false);
    step(&mut tracker, &assets, 61, &stages, &[], true, true, false);
    assert!(tracker.visible.is_none() && tracker.pending_objective == Some(79));
    for tick in 61..=68 { step(&mut tracker, &assets, tick, &stages, &[], true, false, false); }
    assert_eq!(tracker.visible.map(|hint| hint.row), Some(79), "a second request displays after pause");
    step(&mut tracker, &assets, 69, &stages, &[], false, false, false);
    assert!(tracker.visible.is_none() && tracker.pending_objective.is_none());
    step(&mut tracker, &assets, 70, &stages, &[request], false, false, false);
    assert!(tracker.pending_objective.is_none(), "disabled help ignores requests");
}

#[test]
fn objective_help_rearms_on_out_of_order_and_pending_completions() {
    let assets = assets();
    let mut tracker = MapHintTracker::new();
    let before = [stage(0, 0, 1, 0), stage(1, 5, 1, 0)];
    step(&mut tracker, &assets, 0, &before, &[], true, false, true);
    for row in tracker.rows.values_mut() { row.priority = 1; }
    let after = [before[0], stage(1, 5, 2, 0)];
    step(&mut tracker, &assets, 1, &after, &[], true, false, true);
    assert!((72..=80).all(|id| tracker.rows[&id].priority == 6));
    for row in tracker.rows.values_mut() { row.priority = 1; }
    let mut pending = after;
    pending[1].stage_flags = 2;
    step(&mut tracker, &assets, 2, &pending, &[], true, false, true);
    step(&mut tracker, &assets, 3, &after, &[], true, false, true);
    assert!((72..=80).all(|id| tracker.rows[&id].priority == 6));
    assert_eq!([0, 1, 2, 3, 5, 7, 8, 9].map(|kind| objective_help_row(false, Some(kind))),
        [Some(72), Some(75), Some(73), Some(77), Some(79), Some(76), Some(78), Some(74)]);
    assert_eq!(objective_help_row(false, Some(4)), None);
}

#[test]
fn objective_help_automatic_flags_slot_differs_from_forced_text_selector() {
    let assets = assets();
    let mut tracker = MapHintTracker::new();
    let mut owner = stage(0, 0, 1, 0);
    owner.stage_flags = 1;
    let stages = [stage(1, 7, 1, 0), owner];
    step(&mut tracker, &assets, 0, &stages, &[], true, false, false);
    step(&mut tracker, &assets, 1, &stages, &[], true, false, false);
    assert_eq!(tracker.current.map(|hint| hint.row), Some(76));
    let request = CampaignEffect { kind: 0x102, code: 5, value_0: 72, value_1: 8,
        ..CampaignEffect::default() };
    step(&mut tracker, &assets, 2, &stages, &[request], true, false, false);
    assert_eq!(tracker.pending_objective, Some(72));

    let mut missing = MapHintTracker::new();
    step(&mut missing, &assets, 0, &[owner], &[], true, false, false);
    step(&mut missing, &assets, 1, &[owner], &[], true, false, false);
    assert!(missing.current.is_none(), "missing stage cannot shift lookup");

    owner.is_level_end = 1;
    let mut ended = MapHintTracker::new();
    step(&mut ended, &assets, 0, &[owner], &[], true, false, false);
    step(&mut ended, &assets, 1, &[owner], &[], true, false, false);
    assert!(ended.current.is_none(), "level end clears automatic eligibility");
    let final_request = CampaignEffect { value_0: 80, ..request };
    step(&mut ended, &assets, 2, &[owner], &[final_request], true, false, false);
    for tick in 3..=10 { step(&mut ended, &assets, tick, &[owner], &[], true, false, false); }
    assert_eq!(ended.visible.map(|hint| hint.row), Some(80));
}

#[test]
fn objective_help_castle_goal_requires_kind_zero_even_at_zero_percent() {
    let mut assets = assets();
    assets.help_rows.insert(35, super::super::HelpRowDef { row_id: 35, text_record: 0, duration: 50,
        age_threshold: 600, priority: 9, x: 0, y: 0 });
    let mut owner = stage(0, 0, 1, 1);
    owner.stage_flags = 1;
    let mut obs = RenderObservation { session_generation: 1, tick: 0, ..RenderObservation::default() };
    obs.top_status.castle = Some(crate::sim::SourceCastleStatus::default());
    obs.top_status.mana_goal_percent = 0;
    let mut tracker = MapHintTracker::new();
    let stages = [owner, stage(1, 0, 1, 1)];
    tracker.advance(&assets, &obs, None, None, &stages, &[], true, false, false);
    obs.tick = 1;
    tracker.advance(&assets, &obs, None, None, &stages, &[], true, false, false);
    assert_eq!(tracker.current.map(|hint| (hint.row, hint.x)), Some((35, 64)));
    let mut tracker = MapHintTracker::new();
    let other = [owner, stage(1, 7, 1, 1)];
    obs.top_status.mana_goal_percent = 50;
    obs.tick = 0;
    tracker.advance(&assets, &obs, None, None, &other, &[], true, false, false);
    obs.tick = 1;
    tracker.advance(&assets, &obs, None, None, &other, &[], true, false, false);
    assert_ne!(tracker.current.map(|hint| hint.row), Some(35));
}

#[test]
fn objective_help_reach_closure_promotes_player_and_fixed_map_target() {
    let mut assets = assets();
    assets.aperture.fill(255);
    for (id, threshold, priority) in [(2, 600, 2), (81, 160, 5)] {
        assets.help_rows.insert(id, super::super::HelpRowDef { row_id: id, text_record: 0, duration: 50,
            age_threshold: threshold, priority, x: 0, y: 0 });
    }
    let map = MinimapSnapshot { terrain: vec![], coverage: vec![], entities: vec![], marks: vec![
        MinimapMark { kind: 2, help_selector: 81, visible: 0, x: 64, y: 64, ..MinimapMark::default() }
    ] };
    let stages = [stage(0, 5, 1, 0)];
    let request = CampaignEffect { kind: 0x102, code: 5, value_0: 79, value_1: 8,
        ..CampaignEffect::default() };
    let mut tracker = MapHintTracker::new();
    let mut seen = Vec::new();
    for tick in 0..240 {
        let obs = RenderObservation { session_generation: 1, tick, ..RenderObservation::default() };
        let effects = if tick == 0 { std::slice::from_ref(&request) } else { &[] };
        tracker.advance(&assets, &obs, Some(&map), None, &stages, effects, true, false, false);
        if let Some(hint) = tracker.visible && seen.last().copied() != Some(hint.row) {
            if hint.row == 2 { assert_eq!((hint.x, hint.y), (64, 66)); }
            if hint.row == 81 { assert_eq!((hint.x, hint.y), (64, 64)); }
            seen.push(hint.row);
        }
        if seen.len() == 3 { break; }
    }
    assert_eq!(seen, [79, 2, 81]);
}

#[test]
fn objective_help_minimap_anchor_tracks_native_and_scaled_surfaces() {
    assert_eq!(help_anchor_y(false, true, 2, 66), 66);
    assert_eq!(help_anchor_y(false, true, 81, 64), 64);
    assert_eq!(help_anchor_y(false, false, 2, 66), 80);
    assert_eq!(help_anchor_y(false, false, 81, 64), 77);
}
