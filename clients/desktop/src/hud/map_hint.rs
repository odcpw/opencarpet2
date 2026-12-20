//! Source-timed gameplay help selection and minimap callouts.
use std::collections::HashMap;

use super::OriginalHudAssets;
use crate::sim::{CampaignEffect, MinimapEntity, MinimapSnapshot, ObjectiveStageState, RenderObservation, WorldMapSnapshot};

#[derive(Clone, Copy, Debug)]
pub struct ActiveMapHint {
    pub row: u8,
    pub subject: u16,
    pub x: i32,
    pub y: i32,
}

struct HintRowState {
    age: i32,
    priority: i32,
}

fn objective_help_row(level_ended: bool, kind: Option<i8>) -> Option<u8> {
    match sim_core::campaign::objective_speech::ObjectiveContextHelp::for_stage(level_ended, kind) {
        sim_core::campaign::objective_speech::ObjectiveContextHelp::Select(row) => u8::try_from(row).ok(),
        sim_core::campaign::objective_speech::ObjectiveContextHelp::KeepPending => None,
    }
}

pub(super) fn help_anchor_y(low_resolution: bool, native_minimap: bool, row: u8, y: i32) -> i32 {
    if low_resolution || (29..=35).contains(&row) || (native_minimap && matches!(row, 2 | 81)) {
        y
    } else {
        (y * 480 + 399) / 400
    }
}

pub struct MapHintTracker {
    rows: HashMap<u8, HintRowState>,
    marks_scratch: Vec<ActiveMapHint>,
    generation: u64,
    last_tick: u64,
    enabled: bool,
    delay: i32,
    remaining: i32,
    current: Option<ActiveMapHint>,
    pending_objective: Option<u8>,
    previous_objectives: [Option<(u8, i8)>; 8],
    pub visible: Option<ActiveMapHint>,
}

impl MapHintTracker {
    pub fn new() -> Self {
        Self {
            rows: HashMap::new(),
            marks_scratch: Vec::new(),
            generation: 0,
            last_tick: u64::MAX,
            enabled: false,
            delay: 0,
            remaining: 0,
            current: None,
            pending_objective: None,
            previous_objectives: [None; 8],
            visible: None,
        }
    }

    pub fn reset(&mut self) {
        self.rows.clear();
        self.generation = 0;
        self.last_tick = u64::MAX;
        self.enabled = false;
        self.delay = 0;
        self.remaining = 0;
        self.current = None;
        self.pending_objective = None;
        self.previous_objectives = [None; 8];
        self.visible = None;
    }

    fn close_current(&mut self, hud_assets: &OriginalHudAssets) {
        if let Some(cur) = self.current.take() {
            if let (Some(row), Some(def)) = (self.rows.get_mut(&cur.row), hud_assets.help_rows.get(&cur.row)) {
                row.age = 0;
                row.priority = def.priority;
            }
            if cur.row == 79 {
                for id in [2, 81] {
                    if let Some(row) = self.rows.get_mut(&id) { row.priority = 6; }
                }
            }
        }
    }

    /// Mirrors `OriginalHud.advanceMapHints`: advances once per stepped simulation tick.
    pub fn advance(
        &mut self,
        hud_assets: &OriginalHudAssets,
        obs: &RenderObservation,
        minimap: Option<&MinimapSnapshot>,
        world_map: Option<&WorldMapSnapshot>,
        objectives: &[ObjectiveStageState],
        effects: &[CampaignEffect],
        enabled: bool,
        paused: bool,
        suppressed: bool,
    ) {
        if obs.session_generation != self.generation || (enabled && !self.enabled) {
            self.rows.clear();
            for (&id, def) in &hud_assets.help_rows {
                self.rows.insert(
                    id,
                    HintRowState {
                        age: def.age_threshold,
                        priority: if (72..=80).contains(&id) { 6 } else { def.priority },
                    },
                );
            }
            self.current = None;
            self.pending_objective = None;
            self.previous_objectives = [None; 8];
            self.visible = None;
            self.delay = 0;
            self.remaining = 0;
            self.last_tick = u64::MAX;
            self.generation = obs.session_generation;
        }
        self.enabled = enabled;
        if enabled && objectives.iter().any(|stage| self.previous_objectives
            .get(usize::from(stage.stage_slot)).copied().flatten()
            .is_some_and(|(old, flags)| (old != 2 && stage.stage_state == 2)
                || (flags & 2 != 0 && stage.stage_flags & 2 == 0)))
        {
            // sub_58F00 -> sub_88B20 raises every type-7 help priority.
            for id in 72..=80 {
                if let Some(row) = self.rows.get_mut(&id) { row.priority = 6; }
            }
        }
        for stage in objectives {
            if let Some(previous) = self.previous_objectives.get_mut(usize::from(stage.stage_slot)) {
                *previous = Some((stage.stage_state, stage.stage_flags));
            }
        }
        if enabled {
            for event in effects.iter().filter(|event| event.kind == 0x102 && event.code == 5 && event.value_1 == 8) {
                self.close_current(hud_assets);
                self.visible = None;
                self.remaining = 0;
                self.delay = 8;
                if (72..=80).contains(&event.value_0) {
                    self.pending_objective = Some(event.value_0 as u8);
                }
            }
        }
        if !enabled {
            self.visible = None;
            self.current = None;
            self.pending_objective = None;
            return;
        }
        if paused {
            self.visible = None;
            return;
        }
        if obs.tick == self.last_tick {
            return;
        }
        self.last_tick = obs.tick;
        self.visible = None;
        if suppressed {
            self.close_current(hud_assets);
            self.remaining = 0;
            self.delay = 20;
            return;
        }

        let full = obs.map_open && world_map.is_some();
        let entities: &[MinimapEntity] = if full {
            world_map.map(|w| w.entities.as_slice()).unwrap_or(&[])
        } else {
            minimap.map(|m| m.entities.as_slice()).unwrap_or(&[])
        };
        let scale = if full { 1 } else { 2 };
        let max_w = if full { 191 } else { 64 };
        let max_h = if full { 200 } else { 64 };

        self.marks_scratch.clear();
        for row in entities {
            let admitted = row.visible == 1 || (row.visible == 0 && row.help_selector == 27 && row.kind == 1);
            if !admitted
                || row.subject_entity_index == 0
                || !hud_assets.help_rows.contains_key(&row.help_selector)
            {
                continue;
            }
            let x = i32::from(row.x) / scale;
            let y = i32::from(row.y) / scale;
            if row.x < 0 || row.y < 0 || x >= max_w || y >= max_h {
                continue;
            }
            if !full {
                let sy = y * 2;
                let phase = if sy < 64 { 63 - sy } else { sy - 64 } as usize;
                let half = (64 * i32::from(hud_assets.aperture[phase * 4])) >> 8;
                if x * 2 < 64 - half || x * 2 >= 64 + half {
                    continue;
                }
            }
            self.marks_scratch.push(ActiveMapHint {
                row: row.help_selector,
                subject: row.subject_entity_index,
                x: x * 2,
                y: y * 2,
            });
        }

        // The fixed objective rectangle is registered even on its non-flashing
        // frames; the original checks its projected bounds, not its pulse.
        let marks = if full { world_map.map(|map| map.marks.as_slice()) }
            else { minimap.map(|map| map.marks.as_slice()) }.unwrap_or(&[]);
        for mark in marks.iter().filter(|mark| mark.kind == 2 && mark.help_selector == 81) {
            let x = i32::from(mark.x) / scale;
            let y = i32::from(mark.y) / scale;
            if !(3..max_w - 3).contains(&x) || !(3..max_h - 3).contains(&y) { continue; }
            if !full {
                let sy = y * 2;
                let phase = if sy < 64 { 63 - sy } else { sy - 64 } as usize;
                let half = (32 * i32::from(hud_assets.aperture[phase * 4])) >> 8;
                if x < 32 - half + 3 || x >= 32 + half - 3 { continue; }
            }
            self.marks_scratch.push(ActiveMapHint { row: 81, subject: 0, x: x * 2, y: y * 2 });
        }

        if let Some(cur) = self.current {
            if self.remaining > 0 {
                let status_hint = (29..=35).contains(&cur.row) || (72..=80).contains(&cur.row);
                let found = if cur.row == 2 {
                    if full || minimap.is_some() { Some(ActiveMapHint { x: if full { 190 } else { 64 }, y: if full { 202 } else { 66 }, ..cur }) } else { None }
                } else if status_hint {
                    if full && !(72..=80).contains(&cur.row) { None } else { Some(cur) }
                } else {
                    self.marks_scratch
                        .iter()
                        .copied()
                        .find(|m| m.row == cur.row && m.subject == cur.subject)
                };
                if let Some(f) = found {
                    self.current = Some(f);
                    self.visible = Some(f);
                    self.remaining -= 1;
                    if self.remaining == 0 {
                        self.close_current(hud_assets);
                        self.delay = 20;
                    }
                } else {
                    self.close_current(hud_assets);
                    self.remaining = 0;
                    self.delay = 20;
                }
            }
        } else {
            self.delay -= 1;
            if self.delay <= 0 {
                if let Some(row) = self.pending_objective.take() {
                    if let Some(def) = hud_assets.help_rows.get(&row) {
                        self.current = Some(ActiveMapHint { row, subject: 0, x: def.x, y: def.y });
                        self.remaining = def.duration;
                    }
                }
                let mut best: Option<(ActiveMapHint, i32, i32)> = None;
                let owner = objectives.iter().find(|stage| stage.stage_slot == 0);
                let level_ended = owner.is_some_and(|owner| owner.is_level_end != 0);
                // GetHelpPopupTextAndCoords indexes by stage zero's flags, while
                // the forced objective-text hint uses the objective text selector.
                let automatic_kind = owner.filter(|_| !level_ended).and_then(|owner|
                    u8::try_from(owner.stage_flags).ok().and_then(|slot|
                        objectives.iter().find(|stage| stage.stage_slot == slot)))
                    .map(|stage| stage.stage_kind);
                let objective_row = objective_help_row(false, automatic_kind);
                for id in [2u8, 18, 19, 20, 22, 25, 26, 27, 29, 30, 31, 32, 33, 34, 35, 81]
                    .into_iter().chain(objective_row) {
                    // Source clears every eligible automatic row on level end;
                    // a forced row 80 is consumed separately above.
                    if level_ended { continue; }
                    let (Some(info), Some(def)) = (self.rows.get(&id), hud_assets.help_rows.get(&id)) else {
                        continue;
                    };
                    if info.age <= def.age_threshold {
                        continue;
                    }
                    let overdue = info.age - def.age_threshold;
                    if id == 2 {
                        if !full && minimap.is_none() { continue; }
                        let pick = ActiveMapHint { row: id, subject: 0, x: if full { 190 } else { 64 }, y: if full { 202 } else { 66 } };
                        let better = best.as_ref().is_none_or(|(_, bp, bo)| info.priority > *bp || (info.priority == *bp && overdue > *bo));
                        if better { best = Some((pick, info.priority, overdue)); }
                        continue;
                    }
                    if (72..=80).contains(&id) {
                        let better = best.as_ref().is_none_or(|(_, bp, bo)| info.priority > *bp || (info.priority == *bp && overdue > *bo));
                        if better { best = Some((ActiveMapHint { row: id, subject: 0, x: def.x, y: def.y }, info.priority, overdue)); }
                        continue;
                    }
                    if (29..=35).contains(&id) {
                        if full || obs.top_status.castle.is_none() || (id == 35 && automatic_kind != Some(0)) {
                            continue;
                        }
                        let (hx, hy) = if id == 35 {
                            (64 + (i32::from(obs.top_status.mana_goal_percent) * 64) / 100, 38)
                        } else {
                            (def.x, def.y)
                        };
                        let better = best
                            .as_ref()
                            .is_none_or(|(_, bp, bo)| info.priority > *bp || (info.priority == *bp && overdue > *bo));
                        if better {
                            best = Some((ActiveMapHint { row: id, subject: 0, x: hx, y: hy }, info.priority, overdue));
                        }
                        continue;
                    }
                    let mut nearest: Option<ActiveMapHint> = None;
                    let mut best_dist = i64::MAX;
                    for &cand in self.marks_scratch.iter().filter(|m| m.row == id) {
                        let dist = if let Some(&(_, ex, ey)) =
                            obs.entity_positions.iter().find(|&&(a, _, _)| a == cand.subject)
                        {
                            let dx = (((ex - obs.player_x + 32768) & 65535) - 32768) as i64;
                            let dy = (((ey - obs.player_y + 32768) & 65535) - 32768) as i64;
                            dx * dx + dy * dy
                        } else {
                            (cand.x as i64 - 64).pow(2) + (cand.y as i64 - 64).pow(2)
                        };
                        if dist < best_dist {
                            best_dist = dist;
                            nearest = Some(cand);
                        }
                    }
                    if let Some(n) = nearest {
                        let better = best
                            .as_ref()
                            .is_none_or(|(_, bp, bo)| info.priority > *bp || (info.priority == *bp && overdue > *bo));
                        if better {
                            best = Some((n, info.priority, overdue));
                        }
                    }
                }
                if self.current.is_none() && let Some((pick, _, _)) = best {
                    let dur = hud_assets.help_rows.get(&pick.row).map(|d| d.duration).unwrap_or(50);
                    self.current = Some(pick);
                    self.remaining = dur;
                }
            }
        }

        for (&id, row) in &mut self.rows {
            if let Some(def) = hud_assets.help_rows.get(&id) {
                row.age += 1;
                if row.age > def.age_threshold * 3 {
                    row.age = def.age_threshold;
                    row.priority = (row.priority + 1).clamp(0, 5);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
