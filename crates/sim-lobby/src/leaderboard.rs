//! Persistent playtest statistics. Live activity belongs to presence.
use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub(crate) struct PlayerStats {
    pub name: String,
    pub sessions_started: u32,
    pub coop_runs: u32,
    pub missions_cleared: u32,
    pub highest_mission: u8,
    pub pvp_wins: u32,
    pub pvp_matches: u32,
    pub bug_reports: u32,
    pub first_seen_unix: u64,
    pub last_seen_unix: u64,
}

#[derive(Serialize)]
pub(crate) struct RankedPlayer<'a> {
    #[serde(flatten)]
    pub stats: &'a PlayerStats,
    pub score: u64,
    pub badges: Vec<Badge>,
    pub activity: Option<&'a str>,
    pub online: bool,
}

impl PlayerStats {
    pub(crate) fn score(&self) -> u64 {
        u64::from(self.missions_cleared) * 50
            + u64::from(self.pvp_wins) * 40
            + u64::from(self.coop_runs) * 15
            + u64::from(self.bug_reports) * 25
            + u64::from(self.sessions_started) * 5
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Tier {
    Bronze,
    Silver,
    Gold,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Badge {
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    tier: Tier,
    description: String,
}

pub(crate) fn compute_badges(player: &PlayerStats) -> Vec<Badge> {
    use Tier::{Bronze, Gold, Silver};

    let mut badges = vec![Badge {
        id: "pioneer",
        icon: "✨",
        label: "Pioneer",
        tier: Bronze,
        description: "Joined the OpenCarpet2 playtest".into(),
    }];
    let mut award = |id, icon, label, tier, description| {
        badges.push(Badge {
            id,
            icon,
            label,
            tier,
            description,
        });
    };
    let count = |n, singular, plural| if n == 1 { singular } else { plural };
    if player.sessions_started > 0 {
        let n = player.sessions_started;
        let (label, tier) = if n >= 10 {
            ("Archmage", Gold)
        } else {
            ("Skyfarer", Bronze)
        };
        award(
            "first_flight",
            "🧙",
            label,
            tier,
            format!(
                "Launched {n} flying-carpet {}",
                count(n, "session", "sessions")
            ),
        );
    }
    if player.coop_runs > 0 {
        let n = player.coop_runs;
        let (label, tier) = if n >= 5 {
            ("Squad Leader", Gold)
        } else {
            ("Wingmate", Bronze)
        };
        award(
            "coop",
            "🤝",
            label,
            tier,
            format!(
                "Flew {n} Co-op {} with friends or wingmen",
                count(n, "run", "runs")
            ),
        );
    }
    if player.missions_cleared > 0 {
        let n = player.missions_cleared;
        let (label, tier) = match n {
            15.. => ("Netherworld Master", Gold),
            5.. => ("Campaign Victor", Silver),
            _ => ("Campaign Victor", Bronze),
        };
        award(
            "campaign",
            "🏰",
            label,
            tier,
            format!("Cleared {n} MC2 {}", count(n, "mission", "missions")),
        );
    }
    if player.pvp_wins > 0 {
        let n = player.pvp_wins;
        let (label, tier) = if n >= 5 {
            ("Warlord", Gold)
        } else {
            ("Arena Champion", Bronze)
        };
        award(
            "arena",
            "⚔️",
            label,
            tier,
            format!("Won {n} PvP {}", count(n, "match", "matches")),
        );
    }
    if player.bug_reports > 0 {
        let n = player.bug_reports;
        let (label, tier) = if n >= 3 {
            ("QA Legend", Gold)
        } else {
            ("Bug Hunter", Bronze)
        };
        award(
            "bug_hunter",
            "🐛",
            label,
            tier,
            format!("Filed {n} playtest bug {}", count(n, "report", "reports")),
        );
    }
    badges
}

pub(crate) const DEFAULT_ACTIVITY: &str = "In Lobby";

pub(crate) fn player_name(name: &str) -> Option<&str> {
    let trimmed = name.trim();
    (trimmed.len() <= 100 && !trimmed.is_empty() && !name.chars().any(char::is_control))
        .then_some(trimmed)
}

pub(crate) fn player_key(name: &str) -> String {
    name.trim().to_lowercase()
}

pub(crate) fn activity_label(activity: &str) -> Option<&str> {
    (activity.len() <= 128 && !activity.chars().any(char::is_control))
        .then(|| activity.trim())
        .map(|label| {
            if label.is_empty() {
                DEFAULT_ACTIVITY
            } else {
                label
            }
        })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StatsEvent {
    pub player: String,
    event: EventKind,
    mission: Option<u8>,
    pub activity: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EventKind {
    MissionClear,
    PvpWin,
    PvpMatch,
    CoopLaunch,
    SoloLaunch,
}

impl StatsEvent {
    pub(crate) fn change(&self) -> Result<Change, &'static str> {
        if player_name(&self.player).is_none() {
            return Err("invalid player name");
        }
        if self
            .activity
            .as_deref()
            .is_some_and(|s| activity_label(s).is_none())
        {
            return Err("invalid activity");
        }
        if let Some(mission) = self.mission
            && (mission == 0 || !matches!(self.event, EventKind::MissionClear))
        {
            return Err("mission must be a positive number on a mission_clear event");
        }
        Ok(match self.event {
            EventKind::MissionClear => Change::MissionClear(self.mission),
            EventKind::PvpWin => Change::PvpWin,
            EventKind::PvpMatch => Change::PvpMatch,
            EventKind::CoopLaunch => Change::Launch { coop: true },
            EventKind::SoloLaunch => Change::Launch { coop: false },
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Change {
    Seen,
    Launch { coop: bool },
    MissionClear(Option<u8>),
    PvpWin,
    PvpMatch,
    BugReport,
}

impl Change {
    fn apply(self, stats: &mut PlayerStats) {
        let counter = match self {
            Self::Seen => return,
            Self::Launch { coop } => {
                if coop {
                    stats.coop_runs = stats.coop_runs.saturating_add(1);
                }
                &mut stats.sessions_started
            }
            Self::MissionClear(mission) => {
                if let Some(mission) = mission {
                    stats.highest_mission = stats.highest_mission.max(mission);
                }
                &mut stats.missions_cleared
            }
            Self::PvpWin => &mut stats.pvp_wins,
            Self::PvpMatch => &mut stats.pvp_matches,
            Self::BugReport => &mut stats.bug_reports,
        };
        *counter = counter.saturating_add(1);
    }
}

pub(crate) struct Store {
    path: PathBuf,
    players: BTreeMap<String, PlayerStats>,
}

impl Store {
    pub(crate) fn open(directory: &Path) -> io::Result<Self> {
        let path = directory.join("players.json");
        let players = match File::open(&path) {
            Ok(file) => serde_json::from_reader(io::BufReader::new(file))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, players })
    }

    pub(crate) fn get(&self, key: &str) -> Option<&PlayerStats> {
        self.players.get(key)
    }

    pub(crate) fn ranked(&self) -> Vec<&PlayerStats> {
        let mut players: Vec<_> = self.players.iter().collect();
        players.sort_by_key(|(key, stats)| (Reverse(stats.score()), *key));
        players.into_iter().map(|(_, stats)| stats).collect()
    }

    /// Called with the shared stats mutex held, so a failed write leaves both
    /// the previous snapshot and the in-memory standings intact.
    pub(crate) fn record(&mut self, names: &[&str], change: Change) -> io::Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let mut updated = self.players.clone();
        let mut seen = BTreeSet::new();
        let mut changed = false;
        for name in names.iter().filter_map(|name| player_name(name)) {
            let key = player_key(name);
            if !seen.insert(key.clone()) {
                continue;
            }
            let stats = updated.entry(key).or_insert_with(|| PlayerStats {
                name: name.to_owned(),
                first_seen_unix: now,
                ..PlayerStats::default()
            });
            changed |= stats.last_seen_unix < now || !matches!(change, Change::Seen);
            stats.last_seen_unix = stats.last_seen_unix.max(now);
            change.apply(stats);
        }
        if changed {
            self.save(&updated)?;
            self.players = updated;
        }
        Ok(())
    }

    fn save(&self, players: &BTreeMap<String, PlayerStats>) -> io::Result<()> {
        let dir = self.path.parent().expect("stats directory");
        fs::create_dir_all(dir)?;
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".players-{}-{id}.tmp", std::process::id()));
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        let result = (|| {
            let mut file = BufWriter::new(file);
            serde_json::to_writer(&mut file, players)?;
            file.write_all(b"\n")?;
            file.flush()?;
            file.get_ref().sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("lobby-stats-{}-{id}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn sessions_and_feedback_persist_under_one_display_name() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.0).unwrap();
        store.record(&["Élan"], Change::Seen).unwrap();
        let first_seen = store.get("élan").unwrap().first_seen_unix;
        store
            .record(&["  ÉLAN ", "élan"], Change::Launch { coop: true })
            .unwrap();
        store
            .record(&["élan"], Change::Launch { coop: false })
            .unwrap();
        store.record(&["Élan"], Change::BugReport).unwrap();

        let reopened = Store::open(&directory.0).unwrap();
        let player = reopened.get("élan").unwrap();
        assert_eq!(reopened.ranked().len(), 1);
        assert_eq!(player.name, "Élan");
        assert_eq!(player.sessions_started, 2);
        assert_eq!(player.coop_runs, 1);
        assert_eq!(player.bug_reports, 1);
        assert_eq!(player.first_seen_unix, first_seen);
        assert!(player.last_seen_unix >= first_seen);
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 1);
    }

    #[test]
    fn failed_write_preserves_stats_for_retry() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.0).unwrap();
        store.record(&["Alice"], Change::BugReport).unwrap();
        let saved = directory.0.join("saved.json");
        fs::rename(&store.path, &saved).unwrap();
        fs::create_dir(&store.path).unwrap();
        assert!(store.record(&["alice"], Change::BugReport).is_err());
        assert_eq!(store.get("alice").unwrap().bug_reports, 1);
        assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 2);
        fs::remove_dir(&store.path).unwrap();
        fs::rename(saved, &store.path).unwrap();
        store.record(&["alice"], Change::BugReport).unwrap();
        assert_eq!(
            Store::open(&directory.0)
                .unwrap()
                .get("alice")
                .unwrap()
                .bug_reports,
            2
        );
    }

    #[test]
    fn ranking_uses_score_then_normalized_name() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.0).unwrap();
        for (name, change) in [
            ("Zoe", Change::PvpWin),
            ("Zoe", Change::Launch { coop: true }),
            ("Amy", Change::MissionClear(Some(5))),
            ("Amy", Change::MissionClear(Some(2))),
            ("Amy", Change::PvpMatch),
            ("Ben", Change::BugReport),
            ("Ben", Change::BugReport),
            ("Ben", Change::Launch { coop: false }),
            ("Ben", Change::Launch { coop: false }),
        ] {
            store.record(&[name], change).unwrap();
        }
        let ranked = store.ranked();
        assert_eq!(
            ranked
                .iter()
                .map(|p| (p.name.as_str(), p.score()))
                .collect::<Vec<_>>(),
            [("Amy", 100), ("Ben", 60), ("Zoe", 60)]
        );
        assert_eq!(ranked[0].highest_mission, 5);
        assert_eq!(ranked[0].pvp_matches, 1);
    }

    #[test]
    fn badges_unlock_and_upgrade_at_their_thresholds() {
        fn tiers(stats: &PlayerStats) -> Vec<(&'static str, &'static str, Tier)> {
            compute_badges(stats)
                .into_iter()
                .map(|b| (b.id, b.label, b.tier))
                .collect()
        }
        use Tier::{Bronze, Gold, Silver};
        let mut stats = PlayerStats::default();
        assert_eq!(tiers(&stats), [("pioneer", "Pioneer", Bronze)]);
        stats = PlayerStats {
            sessions_started: 9,
            coop_runs: 4,
            missions_cleared: 4,
            pvp_wins: 4,
            bug_reports: 2,
            ..stats
        };
        assert_eq!(
            tiers(&stats)[1..],
            [
                ("first_flight", "Skyfarer", Bronze),
                ("coop", "Wingmate", Bronze),
                ("campaign", "Campaign Victor", Bronze),
                ("arena", "Arena Champion", Bronze),
                ("bug_hunter", "Bug Hunter", Bronze),
            ]
        );
        stats.missions_cleared = 5;
        assert_eq!(tiers(&stats)[3], ("campaign", "Campaign Victor", Silver));
        stats.sessions_started = 10;
        stats.coop_runs = 5;
        stats.missions_cleared = 15;
        stats.pvp_wins = 5;
        stats.bug_reports = 3;
        assert_eq!(
            tiers(&stats)[1..],
            [
                ("first_flight", "Archmage", Gold),
                ("coop", "Squad Leader", Gold),
                ("campaign", "Netherworld Master", Gold),
                ("arena", "Warlord", Gold),
                ("bug_hunter", "QA Legend", Gold),
            ]
        );
    }

    #[test]
    fn malformed_events_are_rejected_before_recording() {
        for invalid in [
            json!({"player":"Alice","event":"win"}),
            json!({"player":"  ","event":"pvp_match"}),
            json!({"player":"Alice\nBob","event":"pvp_match"}),
            json!({"player":"Alice","event":"mission_clear","mission":0}),
            json!({"player":"Alice","event":"mission_clear","mission":256}),
            json!({"player":"Alice","event":"pvp_win","mission":2}),
            json!({"player":"Alice","event":"solo_launch","activity":"x".repeat(129)}),
            json!({"player":"Alice","event":"coop_launch","activity":false}),
            json!({"player":"Alice","event":"pvp_win","wins":5}),
        ] {
            assert!(
                !serde_json::from_value::<StatsEvent>(invalid.clone())
                    .is_ok_and(|event| event.change().is_ok()),
                "accepted {invalid}"
            );
        }
        let event: StatsEvent =
            serde_json::from_value(json!({"player":" Alice ","event":"mission_clear"})).unwrap();
        assert!(matches!(event.change(), Ok(Change::MissionClear(None))));
    }
}
