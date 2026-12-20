//! One isolated campaign instance. Replay never asks the pilots for inputs.

use crate::{Case, Mode, Result, pilot};
use serde::{Deserialize, Serialize};
use sim_core::campaign::backend::{Mc2CampaignBackend, Mc2RuntimePackageResolver};
use sim_core::day_indexed_frame::{DayIndexedFrameAssets, render_level2_day_indexed_frame};
use sim_core::game_runtime::{CampaignMenuCommand as Menu, GameRuntime, media::MediaCommand};
use sim_core::game_session::{
    ActorObservation, ActorPageRequest, GameCommand, GameCompletionStatus, GameRenderObservation,
    GameSession, GameSessionBackend, LateralControl, MAX_ACTOR_PAGE_SIZE, SessionGuard, TurnBatch,
};
use sim_net::peer::DIGEST_INTERVAL_TICKS;
use std::collections::BTreeSet;
use std::io::{BufWriter, Write};
use std::path::Path;

const ACTOR_INTERVAL: u32 = 12;

// Stream the same observations the pilot reads. Long sweeps should not
// retain an additional copy of every actor in memory.
struct ActorLog(Option<BufWriter<std::fs::File>>);

impl ActorLog {
    fn open(pass: Pass<'_>) -> Result<Self> {
        let Pass::Record(Some(path)) = pass else {
            return Ok(Self(None));
        };
        let file = std::fs::File::create_new(path)
            .map_err(|e| format!("create {}: {e}", path.display()))?;
        Ok(Self(Some(BufWriter::new(file))))
    }

    fn observe(
        &mut self,
        coverage: &Coverage,
        views: &[GameRenderObservation],
        actors: &[ActorObservation],
    ) -> Result<()> {
        #[derive(Serialize)]
        struct Sample<'a> {
            frame: u32,
            tick: u64,
            players: Vec<&'a sim_core::game_session::PlayerPose>,
            actors: &'a [ActorObservation],
        }

        let Some(writer) = &mut self.0 else {
            return Ok(());
        };
        if coverage.ticks.is_multiple_of(ACTOR_INTERVAL) {
            let sample = Sample {
                frame: coverage.ticks,
                tick: coverage.simulation_tick,
                players: views.iter().map(|view| &view.player_pose).collect(),
                actors,
            };
            serde_json::to_writer(&mut *writer, &sample)
                .map_err(|e| format!("write actor sample: {e}"))?;
            writer
                .write_all(b"\n")
                .map_err(|e| format!("write actor sample: {e}"))?;
        }
        Ok(())
    }

    fn finish(self) -> Result<()> {
        if let Some(mut writer) = self.0 {
            writer
                .flush()
                .map_err(|e| format!("flush actor samples: {e}"))?;
        }
        Ok(())
    }
}

type Runtime = GameRuntime<Mc2CampaignBackend>;
type Session = GameSession<Mc2CampaignBackend>;

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Checkpoint {
    tick: u64,
    state: String,
    terrain: String,
    journal: String,
    shared: Option<[u8; 32]>,
}

impl Checkpoint {
    fn read(session: &Session, multiplayer: bool) -> Result<Self> {
        let snapshot = session.snapshot().value;
        Ok(Self {
            tick: snapshot.tick,
            state: format!("{:016x}", snapshot.state_hash),
            terrain: format!("{:016x}", snapshot.terrain_hash),
            journal: snapshot.effect_journal_sha256,
            shared: if multiplayer {
                Some(
                    session
                        .shared_gameplay_digest()
                        .ok_or("missing lockstep digest")?,
                )
            } else {
                None
            },
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Budget,
    Completed,
    ReturnToTitle,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flight {
    version: u8,
    // Earlier flights had no primary view. Reproduce their input boundary.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    boss_camera: bool,
    pub case: Case,
    slots: Vec<u8>,
    commands: Vec<Vec<GameCommand>>,
    checkpoints: Vec<Checkpoint>,
    outcome: Option<End>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wingman_sha256: Option<String>,
}

#[derive(Default, Serialize)]
pub struct Coverage {
    pub ticks: u32,
    pub simulation_tick: u64,
    pub completion: Option<sim_core::game_session::GameCompletion>,
    pub stages_reached: Vec<(u32, u32)>,
    pub exit_started: Option<u32>,
    pub wingman_sha256: Option<String>,
    pub neural_frames: u32,
    pub neural_changes: u32,
    #[serde(skip)]
    effect_head: u64,
    pub pilots: Vec<Track>,
    pub actors: BTreeSet<String>,
    pub stages: u32,
    pub total_stages: u32,
    pub satisfied: bool,
    pub outcome: Option<End>,
}

#[derive(Default, Serialize)]
pub struct Track {
    pub slot: u8,
    pub tiles: usize,
    pub presses: u32,
    pub strafe_left: u32,
    pub strafe_right: u32,
    pub life_drops: u32,
    pub longest_stall: u32,
    pub castle_stage: u8,
    pub peak_castle_mana: i32,
    pub peak_owned_mana: i32,
    pub recoveries: u32,
    #[serde(skip)]
    seen: BTreeSet<(u16, u16)>,
    #[serde(skip)]
    last: Option<(u16, u16, i32)>,
    #[serde(skip)]
    stationary: u32,
}

impl Coverage {
    fn boundary(
        &mut self,
        session: &Session,
        initial: SessionGuard,
        tick: u32,
        views: &[GameRenderObservation],
        last: bool,
    ) -> Result<Option<End>> {
        let guard = session.identity().guard();
        if session.backend().cheats_used() {
            return Err("campaign marked as cheated".into());
        }
        let expected = self.simulation_tick + u64::from(tick > 0);
        let status = session.completion_status(guard).map_err(debug)?.value;
        // The portal cinematic accepts commands while the gameplay tick
        // stands still. Its last frame clears the active flag.
        let paused = guard.expected_tick == self.simulation_tick
            && (views.iter().any(|v| v.exit_sequence_active)
                || (self.exit_started.is_some()
                    && matches!(status, GameCompletionStatus::Completed { .. })));
        if guard.generation != initial.generation
            || guard.session_id != initial.session_id
            || (!paused && guard.expected_tick != expected)
        {
            return Err(format!(
                "unexpected session boundary {guard:?} at frame {tick}"
            ));
        }
        self.simulation_tick = guard.expected_tick;
        self.observe(tick, views)?;
        let end = match status {
            GameCompletionStatus::Invalid { message } => return Err(message),
            GameCompletionStatus::Completed { completion } => {
                self.completion = Some(completion);
                Some(End::Completed)
            }
            _ if views[0].return_to_title_requested => Some(End::ReturnToTitle),
            _ if last => Some(End::Budget),
            _ => None,
        };
        Ok(end)
    }

    pub fn finish(&mut self) {
        // Keep only the counts once a worker has finished this flight.
        for track in &mut self.pilots {
            track.seen.clear();
        }
    }

    fn observe(&mut self, tick: u32, views: &[GameRenderObservation]) -> Result<()> {
        for (track, view) in self.pilots.iter_mut().zip(views) {
            if view.tick != self.simulation_tick
                || view.effect_head != views[0].effect_head
                || view.effect_head < self.effect_head
            {
                return Err(format!(
                    "inconsistent turn or journal for slot {}",
                    track.slot
                ));
            }
            if let Some(error) = &view.source_scoreboard.projection_error {
                return Err(format!("scoreboard projection failed: {error}"));
            }
            track.observe(view);
        }

        self.effect_head = views[0].effect_head;
        self.ticks = tick;
        let progress = &views[0].objective_progress;
        if self.stages != progress.completed_count {
            self.stages_reached.push((tick, progress.completed_count));
        }
        if views.iter().any(|v| v.exit_sequence_active) {
            self.exit_started.get_or_insert(tick);
        }
        self.stages = progress.completed_count;
        self.total_stages = progress.total_count;
        self.satisfied |= progress.all_objectives_satisfied;

        Ok(())
    }

    fn commands(
        &mut self,
        session: &Session,
        guard: SessionGuard,
        case: &Case,
        views: &[GameRenderObservation],
        actors: &mut Vec<ActorObservation>,
        crew: &mut pilot::mission::Crew,
    ) -> Result<Vec<GameCommand>> {
        let tick = self.ticks;
        if tick.is_multiple_of(ACTOR_INTERVAL)
            || (case.policy == crate::Policy::Mission && case.level != 1)
        {
            actors.clear();
            let mut offset = Some(0);
            while let Some(start) = offset {
                let request = ActorPageRequest::new(start, MAX_ACTOR_PAGE_SIZE)
                    .ok_or("invalid actor cursor")?;
                let page = session.actors(guard, request).map_err(debug)?.value;
                actors.extend(page.actors);
                offset = page.next_offset;
            }
            self.actors
                .extend(actors.iter().map(|actor| actor.kind.as_str().to_owned()));
        }
        let objectives = session.objectives(guard).map_err(debug)?.value;
        if case.policy != crate::Policy::Explore {
            let mut commands = crew.commands(session, case, views, &objectives, actors)?;
            (self.neural_frames, self.neural_changes) = crew.usage();
            // Match the browser bridge's 30 Hz clock, including exit frames.
            for cmd in &mut commands {
                cmd.elapsed_centiseconds = 3 + u32::from(tick % 3 == 2);
            }
            return Ok(commands);
        }
        Ok(self
            .pilots
            .iter()
            .enumerate()
            .map(|(i, track)| {
                pilot::fly(
                    case.mode,
                    case.seed,
                    i,
                    views,
                    &objectives,
                    actors,
                    track.stationary,
                )
            })
            .collect())
    }
}

impl Track {
    fn input(&mut self, cmd: &GameCommand) {
        self.presses +=
            u32::from(cmd.cast_left) + u32::from(cmd.cast_right) + u32::from(cmd.cast_selected);
        self.strafe_left += u32::from(cmd.lateral == LateralControl::Negative);
        self.strafe_right += u32::from(cmd.lateral == LateralControl::Positive);
    }

    pub fn strafe_bias(&self, frames: u32) -> Option<(&'static str, u32)> {
        if frames < 200 {
            return None;
        }
        let (dir, count) = if self.strafe_left > self.strafe_right {
            ("left", self.strafe_left)
        } else {
            ("right", self.strafe_right)
        };
        let percent = count * 100 / frames;
        (percent >= 90).then_some((dir, percent))
    }

    fn observe(&mut self, view: &GameRenderObservation) {
        let (x, y) = (view.player_pose.x, view.player_pose.y);
        self.seen.insert((x >> 8, y >> 8));
        self.tiles = self.seen.len();
        if let Some(castle) = view.source_top_status.castle {
            self.castle_stage = self.castle_stage.max(castle.stage);
            self.peak_castle_mana = self.peak_castle_mana.max(castle.mana);
            self.peak_owned_mana = self.peak_owned_mana.max(castle.owner_mana_aggregate);
        }
        let life = view.player_vitals.life;
        if let Some((px, py, previous)) = self.last.replace((x, y, life)) {
            self.recoveries += u32::from(previous <= 0 && life > 0);
            self.life_drops += u32::from(life < previous);
            if (px, py) == (x, y)
                && life > 0
                && view.player_immobilized_ticks == 0
                && !view.exit_sequence_active
                && !view.return_to_title_requested
            {
                self.stationary += 1;
                self.longest_stall = self.longest_stall.max(self.stationary);
            } else {
                self.stationary = 0;
            }
        }
    }
}

fn debug(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

// The results screen keeps input locked while the return film plays. Let
// the same media owner that runs the desktop menu release the input.
fn media_frame(game: &mut Runtime) -> Result<()> {
    game.frontend_media_command(
        game.identity().guard(),
        MediaCommand::Frame {
            elapsed_us: 50_000,
            input: false,
            escape: false,
        },
    )
    .map_err(debug)
}

fn finish_intermission(game: &mut Runtime) -> Result<()> {
    for _ in 0..2400 {
        let Some(media) = game.identity().frontend_media else {
            return Ok(());
        };
        if let Some(error) = media.error {
            return Err(error);
        }
        if media.campaign_return.is_none() {
            return Ok(());
        }
        media_frame(game)?;
    }
    Err("campaign return did not release the results screen".into())
}

/// Keep both players on the earned map across missions. The second player
/// consumes the recorded inputs without asking the pilot for any decisions.
pub(super) fn campaign(catalog: &crate::Catalog, cases: &[Case], out: &Path) -> Result<()> {
    let resolver = catalog.resolver(&cases[0])?;
    let mut players = [
        Runtime::title(1).map_err(debug)?,
        Runtime::title(2).map_err(debug)?,
    ];
    for game in &mut players {
        if let Some(dir) = &catalog.media_cache {
            let bytes = std::fs::read(dir.join("media.json")).map_err(debug)?;
            game.frontend_media_command(
                game.identity().guard(),
                MediaCommand::Install {
                    catalog: serde_json::from_slice(&bytes).map_err(debug)?,
                    startup: false,
                    audio_available: true,
                },
            )
            .map_err(debug)?;
            media_frame(game)?;
        }
        let guard = game.identity().guard();
        let guard = resolver.new_game(game, guard).map_err(debug)?.guard();
        resolver.show_new_game_map(game, guard).map_err(debug)?;
    }
    for case in cases {
        let file = out.join(format!("{:02}-campaign.json", case.level));
        for (index, game) in players.iter_mut().enumerate() {
            let map = game
                .campaign_menu_snapshot()
                .ok_or("missing campaign map")?;
            if map.selected_level_id.as_ref() != Some(&case.id)
                || map.completed_levels != catalog.levels[..case.level - 1]
            {
                return Err(format!("unexpected map before {}: {map:?}", case.level));
            }
            let guard = game.identity().guard();
            resolver
                .campaign_menu_command(game, guard, Menu::StartMission)
                .map_err(debug)?;
            let guard = game.identity().guard();
            resolver
                .open_pending(game, guard, index as u64 + 1)
                .map_err(debug)?;
            let (mut flight, pass) = if index == 0 {
                (Flight::new(case.clone()), Pass::Record(None))
            } else {
                (Flight::read(&file)?, Pass::Replay)
            };
            let mut coverage = Coverage::default();
            let result = flight.fly(catalog, game, vec![0], pass, &mut coverage);
            if index == 0 {
                let mut writer = BufWriter::new(std::fs::File::create_new(&file).map_err(debug)?);
                serde_json::to_writer(&mut writer, &flight).map_err(debug)?;
                writer.flush().map_err(debug)?;
            }
            result.map_err(|e| format!("{} frame {}: {e}", case.id.as_str(), coverage.ticks))?;
            eprintln!(
                "{} {} frames {} stages {}/{} {:?}",
                if index == 0 { "pilot" } else { "replay" },
                coverage.ticks,
                case.id.as_str(),
                coverage.stages,
                coverage.total_stages,
                coverage.outcome
            );
            if coverage.outcome != Some(End::Completed) || coverage.exit_started.is_none() {
                return Err(format!("{} did not earn an exit", case.id.as_str()));
            }
            let guard = game.identity().guard();
            let session = game.session().ok_or("lost mission")?.identity().guard();
            resolver
                .accept_transition(game, guard, session)
                .map_err(debug)?;
            let results = game
                .campaign_menu_snapshot()
                .ok_or("missing campaign results")?;
            if results.completed_levels != catalog.levels[..case.level] {
                return Err(format!("unexpected results after {}", case.id.as_str()));
            }
            finish_intermission(game)?;
            let guard = game.identity().guard();
            resolver
                .campaign_menu_command(game, guard, Menu::DismissResults)
                .map_err(debug)?;
        }
        if players[0].campaign_menu_snapshot() != players[1].campaign_menu_snapshot() {
            return Err(format!(
                "campaign results diverged after {}",
                case.id.as_str()
            ));
        }
    }
    Ok(())
}

fn open(
    resolver: &Mc2RuntimePackageResolver,
    case: &Case,
    runtime_id: u64,
) -> Result<(Runtime, Vec<u8>)> {
    let mut game = Runtime::title(runtime_id).map_err(debug)?;
    let guard = game.identity().guard();
    let guard = resolver.new_game(&mut game, guard).map_err(debug)?.guard();
    if !case.arena {
        resolver
            .show_new_game_map(&mut game, guard)
            .map_err(debug)?;
        for command in [
            Menu::UnlockAllMissions,
            Menu::SelectMission {
                level_id: case.id.clone(),
            },
            Menu::StartMission,
        ] {
            let guard = game.identity().guard();
            resolver
                .campaign_menu_command(&mut game, guard, command)
                .map_err(debug)?;
        }
    }
    let guard = game.identity().guard();
    resolver.open_pending(&mut game, guard, 1).map_err(debug)?;
    let backend = game
        .session_mut()
        .ok_or("mission did not open")?
        .backend_mut();
    let slots = match case.mode {
        Mode::Solo => vec![0],
        mode => backend
            .configure_coop_roster(mode.players(), if mode.competitive() { 3 } else { 0 })
            .map_err(debug)?,
    };
    if slots.len() != usize::from(case.mode.players()) {
        return Err(format!("unexpected roster {slots:?}"));
    }
    Ok((game, slots))
}

// In Uluth the encounter waits for the primary camera to see the boss.
// A render observation alone does not submit visibility. Use the stock
// renderer at half the simulation rate, including during input playback.
// Keep assets local to the flight and load them only on reaching the boss.
#[derive(Default)]
struct BossCamera {
    assets: Option<DayIndexedFrameAssets>,
}

impl BossCamera {
    fn update(&mut self, session: &mut Session, catalog: &crate::Catalog, tick: u32) -> Result<()> {
        if !tick.is_multiple_of(2) {
            return Ok(());
        }
        let sim = session
            .backend()
            .campaign_presentation_source()
            .simulation();
        if sim
            .entities()
            .iter()
            .any(|e| e.active && (e.class, e.model, e.action) == (5, 10, 80))
        {
            self.present(session, catalog)?;
        }
        Ok(())
    }

    fn present(&mut self, session: &mut Session, catalog: &crate::Catalog) -> Result<()> {
        if self.assets.is_none() {
            let path = catalog
                .uluth_cache
                .as_ref()
                .ok_or("missing Uluth presentation cache")?;
            self.assets = Some(DayIndexedFrameAssets::load(path).map_err(debug)?);
        }
        let source = session.backend().campaign_presentation_source();
        let generation = source.generation();
        let frame = render_level2_day_indexed_frame(
            source.inspection(),
            source.simulation(),
            self.assets.as_ref().unwrap(),
            generation,
        )
        .map_err(debug)?;
        session
            .backend_mut()
            .acknowledge_primary_sprite_frame(&frame, generation)
    }
}

fn observe(session: &mut Session, slots: &[u8]) -> Result<Vec<GameRenderObservation>> {
    let backend = session.backend_mut();
    if slots.len() == 1 {
        return Ok(vec![backend.render_observation()]);
    }
    let mut views = Vec::with_capacity(slots.len());
    for &slot in slots {
        backend
            .set_viewer_slot(Some(usize::from(slot)))
            .map_err(debug)?;
        views.push(backend.render_observation());
    }
    backend.set_viewer_slot(None).map_err(debug)?;
    Ok(views)
}

fn step(
    game: &mut Runtime,
    guard: SessionGuard,
    slots: &[u8],
    commands: &[GameCommand],
) -> Result<()> {
    if commands.len() != slots.len() {
        return Err(format!(
            "expected {} inputs, got {}",
            slots.len(),
            commands.len()
        ));
    }
    if slots.len() == 1 {
        game.advance_campaign_player(guard, commands[0].clone())
            .map_err(debug)
    } else {
        let mut batch = TurnBatch::default();
        for (&slot, command) in slots.iter().zip(commands) {
            batch.commands[usize::from(slot)] = Some(command.clone());
        }
        game.step_campaign_turn_batch(guard, batch).map_err(debug)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass<'a> {
    Record(Option<&'a Path>),
    Replay,
    RetryFailure,
}

impl Flight {
    pub fn read(path: &std::path::Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        serde_json::from_slice(&bytes)
            .map_err(|e| format!("invalid flight {}: {e}", path.display()))
    }

    pub fn new(case: Case) -> Self {
        Self {
            version: 1,
            boss_camera: !case.arena
                && case.level == 25
                && case.mode == Mode::Solo
                && case.policy == crate::Policy::Mission,
            case,
            slots: vec![],
            commands: vec![],
            checkpoints: vec![],
            outcome: None,
            wingman_sha256: None,
        }
    }

    pub fn run(
        &mut self,
        catalog: &crate::Catalog,
        runtime_id: u64,
        pass: Pass<'_>,
        coverage: &mut Coverage,
    ) -> Result<()> {
        if self.version != 1 || !(1..=crate::MAX_TICKS).contains(&self.case.ticks) {
            return Err("unsupported recording version or tick budget".into());
        }
        let resolver = catalog.resolver(&self.case)?;
        let (mut game, slots) = open(&resolver, &self.case, runtime_id)?;
        self.fly(catalog, &mut game, slots, pass, coverage)
    }

    fn fly(
        &mut self,
        catalog: &crate::Catalog,
        game: &mut Runtime,
        slots: Vec<u8>,
        pass: Pass<'_>,
        coverage: &mut Coverage,
    ) -> Result<()> {
        let recording = matches!(pass, Pass::Record(_));
        let mut samples = ActorLog::open(pass)?;
        let mut camera = BossCamera::default();
        if recording {
            self.slots.clone_from(&slots);
        } else if self.slots != slots {
            return Err(format!("roster changed from {:?} to {slots:?}", self.slots));
        }
        // A bug fix can legitimately change every later digest. Check the
        // exact attempted inputs, including the final rejected command,
        // without manufacturing a terminal receipt or invoking a pilot.
        if pass == Pass::RetryFailure {
            if self.outcome.is_some()
                || self.commands.is_empty()
                || self.commands.len() > self.case.ticks as usize
            {
                return Err(
                    "expected an incomplete recording with 1..=budget attempted turns".into(),
                );
            }
            for commands in &self.commands {
                let session = game.session_mut().ok_or("lost active mission")?;
                if self.boss_camera {
                    camera.update(session, catalog, coverage.ticks)?;
                }
                let guard = session.identity().guard();
                step(game, guard, &slots, commands)
                    .map_err(|e| format!("turn {} rejected: {e}", coverage.ticks + 1))?;
                coverage.ticks += 1;
            }
            return Ok(());
        }
        coverage.pilots = slots
            .iter()
            .map(|&slot| Track {
                slot,
                ..Track::default()
            })
            .collect();
        let initial = game.session().unwrap().identity().guard();
        let mut checkpoint = 0;
        let mut actors = vec![];
        let mut crew = if recording {
            self.wingman_sha256 = catalog.wingman.as_ref().map(|m| m.sha256.clone());
            pilot::mission::Crew::new(&self.case, catalog.wingman.as_ref())?
        } else {
            pilot::mission::Crew::default()
        };
        coverage.wingman_sha256.clone_from(&self.wingman_sha256);
        for tick in 0..=self.case.ticks {
            let session = game.session_mut().ok_or("lost active mission")?;
            let guard = session.identity().guard();
            if self.boss_camera {
                camera.update(session, catalog, tick)?;
            }
            let views = observe(session, &slots)?;
            let end = coverage.boundary(session, initial, tick, &views, tick == self.case.ticks)?;
            if pass == Pass::Replay
                && self.outcome.is_none()
                && self.commands.len() == tick as usize
            {
                return Err(format!(
                    "accepted all {tick} inputs of an incomplete flight, no terminal receipt to verify"
                ));
            }
            if end.is_some() || u64::from(tick).is_multiple_of(DIGEST_INTERVAL_TICKS) {
                let actual = Checkpoint::read(session, slots.len() > 1)?;
                if recording {
                    self.checkpoints.push(actual);
                } else if self.checkpoints.get(checkpoint) != Some(&actual) {
                    return Err(format!(
                        "checkpoint mismatch at tick {tick}: expected {:?}, got {actual:?}",
                        self.checkpoints.get(checkpoint)
                    ));
                }
                checkpoint += 1;
            }
            if end.is_some() {
                coverage.outcome = end;
                if recording {
                    samples.finish()?;
                    self.outcome = end;
                } else if end != self.outcome
                    || self.commands.len() != tick as usize
                    || checkpoint != self.checkpoints.len()
                {
                    return Err(format!(
                        "recording length or outcome differs at tick {tick}"
                    ));
                }
                return Ok(());
            }
            if recording {
                let inputs = coverage.commands(
                    session,
                    guard,
                    &self.case,
                    &views,
                    &mut actors,
                    &mut crew,
                )?;
                samples.observe(coverage, &views, &actors)?;
                self.commands.push(inputs);
            }
            let commands = self
                .commands
                .get(tick as usize)
                .ok_or_else(|| format!("missing input at tick {tick}"))?;
            for (track, cmd) in coverage.pilots.iter_mut().zip(commands) {
                track.input(cmd);
            }
            step(game, guard, &slots, commands)
                .map_err(|e| format!("turn {} rejected: {e}", tick + 1))?;
        }
        unreachable!("budget terminates the last tick")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;
    use std::path::Path;

    #[test]
    #[ignore = "requires the installed campaign"]
    fn uluth_renders_a_real_primary_view_and_preserves_older_recordings() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let flight = Flight::new(Case {
            level: 25,
            id: catalog.levels[24].clone(),
            arena: false,
            policy: crate::Policy::Mission,
            mode: Mode::Solo,
            ticks: 4,
            seed: 0,
        });
        let mut encoded = serde_json::to_value(&flight).unwrap();
        assert_eq!(encoded["boss_camera"], true);
        encoded.as_object_mut().unwrap().remove("boss_camera");
        assert!(
            !serde_json::from_value::<Flight>(encoded)
                .unwrap()
                .boss_camera
        );
        let resolver = catalog.resolver(&flight.case).unwrap();
        let (mut game, _) = open(&resolver, &flight.case, 1).unwrap();
        let session = game.session_mut().unwrap();
        let mut camera = BossCamera::default();
        camera.update(session, &catalog, 0).unwrap();
        assert!(camera.assets.is_none());
        camera.present(session, &catalog).unwrap();
        assert!(camera.assets.is_some());
    }

    #[test]
    #[ignore = "requires the installed campaign"]
    fn replay_checks_inputs_roster_and_receipts_without_running_the_pilot() {
        let manifest =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/mc2/game-manifest.json");
        let catalog = Catalog::load(&manifest, false).unwrap();
        let mut flight = Flight::new(Case {
            policy: crate::Policy::Explore,
            level: 1,
            id: catalog.levels[0].clone(),
            arena: false,
            mode: Mode::Coop2,
            ticks: 23,
            seed: 0,
        });
        let replay =
            |flight: &mut Flight| flight.run(&catalog, 2, Pass::Replay, &mut Coverage::default());
        flight
            .run(&catalog, 1, Pass::Record(None), &mut Coverage::default())
            .unwrap();
        assert_eq!(
            flight
                .checkpoints
                .iter()
                .map(|p| p.tick)
                .collect::<Vec<_>>(),
            vec![0, DIGEST_INTERVAL_TICKS, 23]
        );
        flight.case.seed = 99;
        replay(&mut flight).unwrap();
        flight.slots.swap(0, 1);
        assert!(replay(&mut flight).unwrap_err().contains("roster changed"));
        flight.slots.swap(0, 1);
        let command = flight.commands[0].pop().unwrap();
        assert!(
            replay(&mut flight)
                .unwrap_err()
                .contains("expected 2 inputs")
        );
        flight.commands[0].push(command);
        flight.checkpoints[1].shared.as_mut().unwrap()[0] ^= 1;
        assert!(
            replay(&mut flight)
                .unwrap_err()
                .contains("checkpoint mismatch at tick 20")
        );
        flight.checkpoints[1].shared.as_mut().unwrap()[0] ^= 1;
        let retry = |flight: &mut Flight, coverage: &mut Coverage| {
            flight.run(&catalog, 3, Pass::RetryFailure, coverage)
        };
        assert!(retry(&mut flight, &mut Coverage::default()).is_err());
        let outcome = flight.outcome.take();
        let mut retried = Coverage::default();
        retry(&mut flight, &mut retried).unwrap();
        assert_eq!(retried.ticks, 23);
        assert!(retried.outcome.is_none());
        assert!(flight.outcome.is_none());
        let last = flight.commands.last_mut().unwrap().pop().unwrap();
        assert!(
            retry(&mut flight, &mut Coverage::default())
                .unwrap_err()
                .contains("turn 23 rejected")
        );
        flight.commands.last_mut().unwrap().push(last);
        assert!(
            replay(&mut flight)
                .unwrap_err()
                .contains("incomplete flight")
        );
        flight.outcome = outcome;
        flight.checkpoints.pop();
        assert!(
            replay(&mut flight)
                .unwrap_err()
                .contains("checkpoint mismatch at tick 23")
        );
    }

    #[test]
    fn flags_persistent_lateral_input_only_after_a_real_sample() {
        let mut track = Track::default();
        let cmd = GameCommand {
            lateral: LateralControl::Negative,
            ..Default::default()
        };
        for _ in 0..180 {
            track.input(&cmd);
        }
        assert_eq!(track.strafe_bias(180), None);
        assert_eq!(track.strafe_bias(200), Some(("left", 90)));
        assert_eq!(track.strafe_bias(201), None);
    }

    fn night_spire(catalog: &Catalog, policy: crate::Policy, mode: Mode, ticks: u32) -> Flight {
        Flight::new(Case {
            level: 1,
            id: catalog.levels[0].clone(),
            arena: false,
            policy,
            mode,
            ticks,
            seed: 0,
        })
    }

    #[test]
    #[ignore = "requires the installed campaign"]
    fn darklava_routes_around_the_wall_on_the_way_to_the_first_house() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let mut flight = Flight::new(Case {
            level: 16,
            id: catalog.levels[15].clone(),
            arena: false,
            policy: crate::Policy::Mission,
            mode: Mode::Solo,
            ticks: 600,
            seed: 1,
        });
        assert!(flight.case.id.as_str().ends_with(".darklava"));
        let mut live = Coverage::default();
        flight
            .run(&catalog, 1, Pass::Record(None), &mut live)
            .unwrap();
        // Turning in circles by the starting wall can lower the stall count
        // while still only visiting the first handful of tiles.
        assert!(
            live.pilots[0].tiles > 30,
            "visited {} tiles",
            live.pilots[0].tiles
        );
        assert!(
            live.pilots[0].longest_stall < 100,
            "stalled for {} frames",
            live.pilots[0].longest_stall
        );
        flight
            .run(&catalog, 2, Pass::Replay, &mut Coverage::default())
            .unwrap();
    }

    #[test]
    #[ignore = "requires the installed campaign"]
    fn earned_exit_and_castle_survive_a_fresh_replay() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let mut flight = night_spire(&catalog, crate::Policy::Mission, Mode::Solo, 4600);
        let mut live = Coverage::default();
        flight
            .run(&catalog, 1, Pass::Record(None), &mut live)
            .unwrap();
        assert_eq!(live.outcome, Some(End::Completed));
        assert_eq!(live.stages, 5);
        assert!(live.satisfied && live.exit_started.is_some());
        assert!(live.pilots[0].castle_stage > 0 && live.pilots[0].peak_castle_mana > 0);
        assert!(live.simulation_tick < u64::from(live.ticks));
        let stats = live
            .completion
            .as_ref()
            .unwrap()
            .statistics
            .as_ref()
            .unwrap();
        assert!(stats.time_taken_seconds > 0 && stats.mana_collected_percent >= 15);
        let mut replay = Coverage::default();
        flight.run(&catalog, 2, Pass::Replay, &mut replay).unwrap();
        assert_eq!(live.completion, replay.completion);
        assert_eq!(live.stages_reached, replay.stages_reached);
    }

    #[test]
    #[ignore = "requires the installed campaign"]
    fn payahandra_tracks_moving_targets_and_returns_through_the_exit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let mut flight = Flight::new(Case {
            level: 2,
            id: catalog.levels[1].clone(),
            arena: false,
            policy: crate::Policy::Mission,
            mode: Mode::Solo,
            ticks: 5000,
            seed: 0,
        });
        let mut live = Coverage::default();
        flight
            .run(&catalog, 1, Pass::Record(None), &mut live)
            .unwrap();
        assert_eq!(live.outcome, Some(End::Completed));
        assert_eq!(live.stages, 5);
        assert!(live.satisfied && live.exit_started.is_some());
        let mut replay = Coverage::default();
        flight.run(&catalog, 2, Pass::Replay, &mut replay).unwrap();
        assert_eq!(live.completion, replay.completion);
    }

    #[test]
    #[ignore = "requires the installed campaign"]
    fn neural_partner_moves_and_replays_without_weights() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut catalog = Catalog::load(&root.join("games/mc2/game-manifest.json"), false).unwrap();
        let model = pilot::mission::Checkpoint::load(&root.join("mods/neural-wizards")).unwrap();
        let hash = model.sha256.clone();
        catalog.wingman = Some(model);
        let mut flight = night_spire(&catalog, crate::Policy::Wingman, Mode::Coop2, 90);
        let mut live = Coverage::default();
        flight
            .run(&catalog, 1, Pass::Record(None), &mut live)
            .unwrap();
        assert!(live.neural_changes > 0 && live.neural_frames == 90);
        assert_eq!(flight.wingman_sha256.as_ref(), Some(&hash));
        assert!(live.pilots[1].tiles > 1);
        catalog.wingman = None;
        let mut replay = Coverage::default();
        flight.run(&catalog, 2, Pass::Replay, &mut replay).unwrap();
        assert_eq!(replay.neural_frames, 0);
        assert_eq!(live.pilots[1].tiles, replay.pilots[1].tiles);
    }
}
