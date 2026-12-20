//! Deterministic headless campaign playtests. See ENGINE.md for examples.

mod catalog;
mod flight;
mod options;
mod pilot;
mod report;

use catalog::Catalog;
use flight::{Coverage, Flight, Pass};
use options::Options;
use report::Row;
use serde::{Deserialize, Serialize};
use sim_core::game_definition::SemanticLevelId;
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Instant,
};

type Result<T> = std::result::Result<T, String>;
const MAX_TICKS: u32 = 200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Solo,
    Coop2,
    Coop3,
    Coop4,
    Pvp2,
    Pvp3,
    Pvp4,
}

impl Mode {
    fn competitive(self) -> bool {
        matches!(self, Self::Pvp2 | Self::Pvp3 | Self::Pvp4)
    }

    fn players(self) -> u8 {
        match self {
            Self::Solo => 1,
            Self::Coop2 | Self::Pvp2 => 2,
            Self::Coop3 | Self::Pvp3 => 3,
            Self::Coop4 | Self::Pvp4 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Policy {
    #[default]
    Explore,
    Mission,
    Wingman,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Case {
    #[serde(default)]
    policy: Policy,
    #[serde(default)]
    arena: bool,
    level: usize,
    id: SemanticLevelId,
    mode: Mode,
    seed: u32,
    ticks: u32,
}

fn run_pass(
    flight: &mut Flight,
    catalog: &Catalog,
    id: u64,
    pass: Pass<'_>,
    coverage: &mut Coverage,
) -> Result<()> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flight.run(catalog, id, pass, coverage)
    }))
    .unwrap_or_else(|panic| {
        Err(format!(
            "panic after {} turns: {}",
            coverage.ticks,
            panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic")
        ))
    })
}

fn exercise(catalog: &Catalog, id: u64, case: &Case, out: &Path, samples: bool) -> Row {
    let file = format!("{:02}-{}-{}.json", case.level, case.mode.name(), case.seed);
    let mut flight = Flight::new(case.clone());
    let mut coverage = Coverage::default();
    let path = samples.then(|| out.join(&file).with_extension("actors.jsonl"));
    let recording = run_pass(
        &mut flight,
        catalog,
        id,
        Pass::Record(path.as_deref()),
        &mut coverage,
    );
    coverage.finish();
    // Publish attempted inputs even when a command was rejected or the replay fails.
    let saved = serde_json::to_vec(&flight)
        .map_err(|e| e.to_string())
        .and_then(|bytes| fs::write(out.join(&file), bytes).map_err(|e| e.to_string()));
    drop(flight);
    let replay = saved.and_then(|()| {
        let mut recorded = Flight::read(&out.join(&file))?;
        run_pass(
            &mut recorded,
            catalog,
            id + 1,
            Pass::Replay,
            &mut Coverage::default(),
        )
    });
    let error = match (recording, replay) {
        (Ok(()), Ok(())) => None,
        (Ok(()), Err(e)) => Some(format!("replay failed: {e}")),
        (Err(e), Err(second)) if e == second => Some(format!("reproduced: {e}")),
        (Err(e), other) => Some(format!("recording failed: {e}, replay: {other:?}")),
    };
    if let Some(message) = &error {
        eprintln!("{file}  {message}");
    }
    Row {
        case: case.clone(),
        file,
        coverage,
        error,
    }
}

fn sweep(
    catalog: &Catalog,
    cases: &[Case],
    workers: usize,
    out: &Path,
    samples: bool,
) -> Result<Vec<Row>> {
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for _ in 0..workers.min(cases.len()) {
            let handle = thread::Builder::new()
                .stack_size(16 * 1024 * 1024)
                .spawn_scoped(scope, || {
                    let mut rows = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(case) = cases.get(index) else { break };
                        // The catalog keys pending state by runtime identity.
                        rows.push(exercise(catalog, 2 * index as u64 + 1, case, out, samples));
                    }
                    rows
                })
                .map_err(|e| format!("launch worker: {e}"))?;
            handles.push(handle);
        }
        let mut rows = Vec::new();
        for handle in handles {
            rows.extend(handle.join().map_err(|_| "worker panic")?);
        }
        rows.sort_by(|a, b| a.file.cmp(&b.file));
        Ok(rows)
    })
}

fn main() -> Result<()> {
    let Some(options) = Options::parse(std::env::args().skip(1))? else {
        return Ok(());
    };
    let start = Instant::now();
    if let Some(file) = options.replay {
        let mut flight = Flight::read(&file)?;
        let catalog = Catalog::load(&options.game, flight.case.arena)?;
        let mut coverage = Coverage::default();
        if options.retry_failure {
            run_pass(&mut flight, &catalog, 1, Pass::RetryFailure, &mut coverage)?;
            println!(
                "Accepted all {} attempted turns on {}. No completion or digest verified.",
                coverage.ticks,
                flight.case.id.as_str()
            );
            return Ok(());
        }
        run_pass(&mut flight, &catalog, 1, Pass::Replay, &mut coverage)?;
        println!(
            "Verified {} frames on {} ({:?}, {} of {} stages)",
            coverage.ticks,
            flight.case.id.as_str(),
            coverage.outcome.unwrap(),
            coverage.stages,
            coverage.total_stages
        );
        return Ok(());
    }
    let mut catalog = Catalog::load(&options.game, options.arenas)?;
    if options.policy == Policy::Wingman {
        catalog.wingman = Some(pilot::mission::Checkpoint::load(Path::new(
            "mods/neural-wizards",
        ))?);
    }
    let cases = options.cases(&catalog.levels)?;
    let out = &options.out;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::create_dir(out)
        .map_err(|e| format!("need a new output directory {}: {e}", out.display()))?;
    eprintln!(
        "Running {} flights and replays in {}",
        cases.len(),
        out.display()
    );
    if options.continuous {
        return flight::campaign(&catalog, &cases, out);
    }
    let rows = sweep(&catalog, &cases, options.workers, out, options.samples)?;
    let missing = report::write(out, &rows)?;
    let failed = rows.iter().filter(|row| row.error.is_some()).count();
    let ticks: u64 = rows.iter().map(|r| u64::from(r.coverage.ticks)).sum();
    println!(
        "{} flights, {ticks} live frames, {failed} failures in {:.1}s. See {}/index.html",
        rows.len(),
        start.elapsed().as_secs_f64(),
        out.display()
    );
    if options.require_wins && !missing.is_empty() {
        return Err(format!(
            "{failed} failed checks, no verified win on levels {missing:?}"
        ));
    }
    if failed > 0 {
        return Err(format!("{failed} campaign checks failed"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the installed campaign"]
    fn possession_contacts_survive_the_original_rejection_turns() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let out = tempfile::tempdir_in(root.join("target")).unwrap();
        // Night Spire co-op rejected turn 351 when a pulse occupied a
        // retained target address. Beleem solo rejected the flyer on 365.
        let cases = [("night_spire", Mode::Coop2), ("beleem", Mode::Solo)].map(|(name, mode)| {
            let index = catalog
                .levels
                .iter()
                .position(|id| id.as_str().rsplit('.').next() == Some(name))
                .unwrap();
            Case {
                policy: Policy::Explore,
                arena: false,
                level: index + 1,
                id: catalog.levels[index].clone(),
                mode,
                seed: 0,
                ticks: 410,
            }
        });
        let rows = sweep(&catalog, &cases, 2, out.path(), true).unwrap();
        assert_eq!(rows.len(), cases.len());
        for row in rows {
            assert!(row.error.is_none(), "{}: {:?}", row.file, row.error);
            assert_eq!(row.coverage.ticks, row.case.ticks);
            let path = out.path().join(&row.file).with_extension("actors.jsonl");
            let samples = fs::read_to_string(path).unwrap();
            assert_eq!(samples.lines().count(), 35);
            for (i, line) in samples.lines().enumerate() {
                let data: serde_json::Value = serde_json::from_str(line).unwrap();
                assert_eq!(data["frame"], i * 12);
                assert_eq!(data["tick"], i * 12);
                assert_eq!(
                    data["players"].as_array().unwrap().len(),
                    usize::from(row.case.mode.players())
                );
                assert!(data["actors"].is_array());
            }
        }
    }
}
