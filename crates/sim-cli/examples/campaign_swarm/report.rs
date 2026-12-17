//! Portable, deterministic reports. No timing or worker IDs in saved results.

use crate::{
    Case, Result,
    flight::{Coverage, End},
};
use serde::Serialize;
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

#[derive(Serialize)]
pub struct Row {
    pub case: Case,
    pub file: String,
    pub coverage: Coverage,
    pub error: Option<String>,
}

#[derive(Serialize)]
struct Totals {
    started: usize,
    setup_errors: usize,
    failures: usize,
    verified_wins: usize,
    levels_won: Vec<usize>,
    levels_without_win: Vec<usize>,
    completion_percent: Option<f64>,
    budget: usize,
    returned: usize,
}

impl Totals {
    fn count(rows: &[Row]) -> Self {
        let setup_errors = rows
            .iter()
            .filter(|r| r.error.is_some() && r.coverage.pilots.is_empty())
            .count();
        let started = rows.len() - setup_errors;
        let failures = rows.iter().filter(|r| r.error.is_some()).count() - setup_errors;
        let count = |end| {
            rows.iter()
                .filter(|r| r.error.is_none() && r.coverage.outcome == Some(end))
                .count()
        };
        let verified_wins = count(End::Completed);
        let mut wins = BTreeMap::new();
        for row in rows {
            *wins.entry(row.case.level).or_insert(false) |=
                row.error.is_none() && row.coverage.outcome == Some(End::Completed);
        }
        let (levels_won, levels_without_win) = wins.keys().copied().partition(|level| wins[level]);
        #[allow(clippy::cast_precision_loss)]
        let completion_percent =
            (started != 0).then(|| 100. * verified_wins as f64 / started as f64);
        Self {
            started,
            setup_errors,
            failures,
            verified_wins,
            levels_won,
            levels_without_win,
            completion_percent,
            budget: count(End::Budget),
            returned: count(End::ReturnToTitle),
        }
    }

    fn headline(&self) -> String {
        let rate = self
            .completion_percent
            .map_or_else(|| "no starts".into(), |n| format!("{n:.1}%"));
        format!(
            "{} verified wins in {} starts ({rate}) · {} reached the budget · {} returned to title",
            self.verified_wins, self.started, self.budget, self.returned
        )
    }
}

impl Row {
    fn status(&self) -> &'static str {
        if self.error.is_some() {
            if self.coverage.pilots.is_empty() {
                "Setup failed"
            } else {
                "Failed"
            }
        } else if self
            .coverage
            .pilots
            .iter()
            .any(|p| p.longest_stall >= 100 || p.strafe_bias(self.coverage.ticks).is_some())
        {
            "Review"
        } else {
            "Matched"
        }
    }

    fn render(&self, table: &mut String) {
        let c = &self.coverage;
        let name = self
            .case
            .id
            .as_str()
            .rsplit('.')
            .next()
            .unwrap()
            .replace('_', " ");
        let end = match c.outcome {
            Some(End::Budget) => "Budget",
            Some(End::Completed) => "Completed",
            Some(End::ReturnToTitle) => "Return to title",
            None => "Stopped",
        };
        let tiles = c
            .pilots
            .iter()
            .map(|p| p.tiles.to_string())
            .collect::<Vec<_>>()
            .join(" / ");
        let presses: u32 = c.pilots.iter().map(|p| p.presses).sum();
        let drops: u32 = c.pilots.iter().map(|p| p.life_drops).sum();
        let stall = c.pilots.iter().map(|p| p.longest_stall).max().unwrap_or(0);
        let status = self.status();
        let policy = match self.case.policy {
            crate::Policy::Mission => "Mission",
            crate::Policy::Explore => "Explore",
            crate::Policy::Wingman => "Neural partner",
        };
        let castle = c.pilots.first().filter(|p| p.castle_stage > 0).map_or_else(
            || "—".into(),
            |p| {
                format!(
                    "{}<small>{} mana</small>",
                    p.castle_stage, p.peak_castle_mana
                )
            },
        );
        let mut notes = String::new();
        if let Some(start) = c.exit_started {
            write!(notes, "Exit at frame {start}").unwrap();
        }
        if let Some(stats) = c
            .completion
            .as_ref()
            .and_then(|completion| completion.statistics.as_ref())
        {
            if !notes.is_empty() {
                notes.push_str(" · ");
            }
            write!(
                notes,
                "{}s · {}% hits",
                stats.time_taken_seconds, stats.hit_accuracy_percent
            )
            .unwrap();
        }
        let neural = if c.neural_frames > 0 {
            format!(
                "{} / {} steering changes",
                c.neural_changes, c.neural_frames
            )
        } else {
            String::new()
        };
        let mut detail = self.error.as_deref().map(escape).unwrap_or_default();
        for pilot in &c.pilots {
            if let Some((direction, percent)) = pilot.strafe_bias(c.ticks) {
                write!(
                    detail,
                    " Slot {} strafed {direction} on {percent}% of frames.",
                    pilot.slot
                )
                .unwrap();
            }
        }
        write!(
            table,
            r#"<tr data-status="{status}"><th>{:02} &nbsp;{}</th>
<td>{} · {}<small>{policy}</small><small>{neural}</small></td><td><strong>{status}</strong><small>{detail}</small></td>
<td>{} <small>{end}</small><small>{notes}</small></td><td>{}/{}</td><td>{castle}</td><td>{tiles}</td>
<td>{presses}</td><td>{drops}</td><td>{stall}</td><td><a href="{}">JSON</a></td></tr>"#,
            self.case.level,
            escape(&name),
            self.case.mode.name(),
            self.case.seed,
            c.ticks,
            c.stages,
            c.total_stages,
            self.file
        )
        .unwrap();
    }
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub fn write(out: &Path, rows: &[Row]) -> Result<Vec<usize>> {
    let json = serde_json::to_vec_pretty(rows).map_err(|e| e.to_string())?;
    fs::write(out.join("summary.json"), json).map_err(|e| e.to_string())?;
    let mut table = String::new();
    for status in ["Failed", "Setup failed", "Review", "Matched"] {
        for row in rows.iter().filter(|row| row.status() == status) {
            row.render(&mut table);
        }
    }
    let totals = Totals::count(rows);
    let json = serde_json::to_vec_pretty(&totals).map_err(|e| e.to_string())?;
    fs::write(out.join("totals.json"), json).map_err(|e| e.to_string())?;
    let header = totals.headline();
    println!("{header}");
    let details = format!(
        "{} of {} levels won · {} matched replays · {} failures · {} unavailable starts",
        totals.levels_won.len(),
        totals.levels_won.len() + totals.levels_without_win.len(),
        totals.started - totals.failures,
        totals.failures,
        totals.setup_errors
    );
    let html = include_str!("report.html")
        .replace("{{header}}", &header)
        .replace("{{details}}", &details)
        .replace("{{rows}}", &table);
    fs::write(out.join("index.html"), html).map_err(|e| e.to_string())?;
    Ok(totals.levels_without_win)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_backend_messages_in_local_html() {
        assert_eq!(
            escape("<unavailable> & pending"),
            "&lt;unavailable&gt; &amp; pending"
        );
    }

    #[test]
    fn completion_rate_excludes_unavailable_starts_and_requires_matching_replay() {
        let sample = |outcome, failed: bool, started| {
            let mut coverage = Coverage::default();
            coverage.outcome = outcome;
            if started {
                coverage.pilots.push(crate::flight::Track::default());
            }
            Row {
                case: Case {
                    level: 1,
                    arena: false,
                    id: crate::SemanticLevelId::parse("level.sample.test").unwrap(),
                    mode: crate::Mode::Solo,
                    policy: crate::Policy::Mission,
                    seed: 0,
                    ticks: 100,
                },
                file: "test.json".into(),
                coverage,
                error: failed.then(|| "error".into()),
            }
        };
        let totals = Totals::count(&[
            sample(Some(End::Completed), false, true),
            sample(Some(End::Completed), true, true),
            sample(Some(End::Budget), false, true),
            sample(Some(End::ReturnToTitle), false, true),
            sample(None, true, false),
        ]);
        assert_eq!(totals.started, 4);
        assert_eq!(totals.verified_wins, 1);
        assert_eq!(totals.completion_percent, Some(25.));
        assert_eq!(Totals::count(&[]).completion_percent, None);
        // Repeated wins on one map must not cover up a failed replay on another.
        let mut rows = [
            sample(Some(End::Budget), false, true),
            sample(Some(End::Completed), false, true),
            sample(Some(End::Completed), false, true),
            sample(Some(End::Completed), true, true),
            sample(None, true, false),
        ];
        rows[3].case.level = 3;
        rows[4].case.level = 2;
        let totals = Totals::count(&rows);
        assert_eq!(totals.levels_won, [1]);
        assert_eq!(totals.levels_without_win, [2, 3]);
    }
}
